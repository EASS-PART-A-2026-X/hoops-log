import ipaddress
import logging
import os

from fastapi import APIRouter, HTTPException, Request, status
from sqlalchemy.exc import IntegrityError
from sqlmodel import Session, select

from app.db import SessionDep
from app.deps import CurrentLogin, CurrentUser
from app.security import (
    DUMMY_HASH,
    hash_password,
    issue_token,
    login_attempts,
    login_failures,
    register_attempts,
    utcnow,
    verify_password,
)
from app.users import (
    LoginBody,
    RegisterBody,
    TokenResponse,
    User,
    UserPublic,
    username_key,
)

router = APIRouter(prefix="/auth", tags=["auth"])

BAD_LOGIN = "Wrong username, email or password"

log = logging.getLogger(__name__)


def too_many(wait: int) -> HTTPException:
    return HTTPException(
        status.HTTP_429_TOO_MANY_REQUESTS,
        detail=f"Too many attempts. Try again in {wait} seconds.",
        headers={"Retry-After": str(wait)},
    )


def normalise_ip(value: str) -> str | None:
    """One visitor, one key, however the address is written; None when it is no address.

    IPv4-mapped IPv6 (`::ffff:1.2.3.4`) is the IPv4 address. A plain IPv6 address stands
    for its whole /64, because that is what one household or phone is given: counting
    every /128 would let one visitor mint a new budget per request. A scope id
    (`fe80::1%eth0`) is not part of an address a client could have and is refused.
    """
    try:
        ip = ipaddress.ip_address(value.strip())
    except ValueError:
        return None
    if isinstance(ip, ipaddress.IPv6Address):
        if ip.scope_id:
            return None
        if ip.ipv4_mapped:
            return str(ip.ipv4_mapped)
        return str(ipaddress.ip_network(f"{ip}/64", strict=False))
    return str(ip)


_warned: set[str] = set()


def _warn_once(reason: str) -> None:
    """A wrong CLIENT_IP_HEADER setting would quietly give every visitor one budget."""
    if reason not in _warned:
        _warned.add(reason)
        log.warning(
            "CLIENT_IP_HEADER is set but %s: using the connection's address", reason
        )


def client_ip(request: Request) -> str:
    """Who is calling, for the rate limits.

    By default the address of the connection. Behind a host's proxy that is the proxy's
    address (every visitor looks the same), so a host that writes the visitor's address
    into a header a caller cannot forge can be named with CLIENT_IP_HEADER (Render sits
    behind Cloudflare: `cf-connecting-ip`). Only name a header that the proxy
    overwrites, and only when the app cannot be reached except through that proxy:
    X-Forwarded-For is NOT such a header (a caller can put their own value first), and
    a caller who reaches the app directly would choose their own key. A missing or
    invalid value falls back to the connection's address (and is logged once).
    """
    header = os.getenv("CLIENT_IP_HEADER", "").strip()
    if header:
        raw = request.headers.get(header)
        if raw is None:
            _warn_once(f"the request has no '{header}' header")
        else:
            found = normalise_ip(raw)
            if found is not None:
                return found
            _warn_once(f"'{header}' does not hold an IP address")
    connection = request.client.host if request.client else None
    return (normalise_ip(connection) if connection else None) or connection or "unknown"


def token_response(session: Session, user: User) -> TokenResponse:
    raw, row = issue_token(session, user)
    return TokenResponse(
        token=raw,
        expires_at=row.expires_at,
        user=UserPublic.model_validate(user, from_attributes=True),
    )


def taken(field: str) -> HTTPException:
    return HTTPException(
        status.HTTP_409_CONFLICT,
        detail={"field": field, "message": f"That {field} is already used"},
    )


@router.post(
    "/register",
    response_model=TokenResponse,
    status_code=status.HTTP_201_CREATED,
    summary="Create an account and log in",
)
def register(
    body: RegisterBody, session: SessionDep, request: Request
) -> TokenResponse:
    wait = register_attempts.hit(client_ip(request))
    if wait is not None:
        raise too_many(wait)
    email = str(body.email)
    key = username_key(body.username)
    if session.exec(select(User).where(User.email == email)).first() is not None:
        raise taken("email")
    if session.exec(select(User).where(User.username_key == key)).first() is not None:
        raise taken("username")
    user = User(
        email=email,
        username=body.username,
        username_key=key,
        password_hash=hash_password(body.password),
        created_at=utcnow(),
    )
    session.add(user)
    try:
        session.commit()
    except (
        IntegrityError
    ):  # two sign-ups with the same email or name at the same moment
        session.rollback()
        # The checks above passed, so another sign-up won the race: say which it took.
        if session.exec(select(User).where(User.email == email)).first() is not None:
            raise taken("email") from None
        raise taken("username") from None
    session.refresh(user)
    return token_response(session, user)


@router.post("/login", response_model=TokenResponse, summary="Log in")
def login(body: LoginBody, session: SessionDep, request: Request) -> TokenResponse:
    ip = client_ip(request)
    wait = login_attempts.hit(ip)
    name = body.login.strip().casefold()
    query = select(User).where(
        User.email == name if "@" in name else User.username_key == username_key(name)
    )
    user = session.exec(query).first()
    # The failure budget belongs to the ACCOUNT, not to the way it was typed: "Yuly",
    # "YULY", a full-width spelling and the account's email all reach the same user, so
    # they must spend the same budget. A name that is no account's has its own budget.
    who = f"account:{user.id}" if user else f"unknown:{username_key(name)}"
    failures_key = f"{ip}|{who}"
    wait = wait or login_failures.retry_after(failures_key)
    if wait is not None:
        raise too_many(wait)
    # An unknown account still pays for one hash, so the answer takes as long.
    stored = user.password_hash if user else DUMMY_HASH
    if not verify_password(body.password, stored) or user is None:
        login_failures.hit(failures_key)
        raise HTTPException(status.HTTP_401_UNAUTHORIZED, detail=BAD_LOGIN)
    login_failures.clear(failures_key)
    return token_response(session, user)


@router.get("/me", response_model=UserPublic, summary="Who am I")
def me(user: CurrentUser) -> User:
    return user


@router.post(
    "/logout",
    status_code=status.HTTP_204_NO_CONTENT,
    summary="End this login (the token stops working at once)",
)
def logout(login: CurrentLogin, session: SessionDep) -> None:
    session.delete(login)
    session.commit()
