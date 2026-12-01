import logging
from typing import Literal

from fastapi import APIRouter
from pydantic import BaseModel
from sqlmodel import Session, col, delete, select

from app.db import SessionDep
from app.deps import CurrentUser
from app.models import ChatLine

log = logging.getLogger(__name__)

router = APIRouter(prefix="/chat/history", tags=["chat"])

# The newest lines kept for one account. Older ones are dropped when new ones come in,
# so the table cannot grow without end.
KEEP_LINES = 100


# Start over must beat a chat that was already on its way: each Start over leaves a new
# marker for the account, and a chat saves only if the marker is still the one it saw
# when it began. (In memory: right for one server process, which is how this app runs.)
_started_over: dict[str, object] = {}


def generation_of(key: str) -> object | None:
    return _started_over.get(key)


class HistoryLine(BaseModel):
    role: Literal["user", "deni"]
    text: str


class History(BaseModel):
    lines: list[HistoryLine]


@router.get(
    "",
    response_model=History,
    summary="The saved conversation with Deni of the logged-in account, oldest first",
)
def get_history(user: CurrentUser, session: SessionDep) -> History:
    key = user.username_key
    rows = session.exec(
        select(ChatLine)
        .where(ChatLine.player_key == key)
        .order_by(col(ChatLine.id).desc())
        .limit(KEEP_LINES)
    ).all()
    return History(
        lines=[HistoryLine(role=row.role, text=row.text) for row in reversed(rows)]  # type: ignore[arg-type]
    )


@router.delete(
    "",
    status_code=204,
    summary="Start over: forget the saved conversation of the logged-in account",
)
def start_over(user: CurrentUser, session: SessionDep) -> None:
    key = user.username_key
    _started_over[key] = object()
    session.exec(delete(ChatLine).where(ChatLine.player_key == key))  # type: ignore[arg-type]
    session.commit()


def remember(session: Session, key: str, lines: list[HistoryLine]) -> None:
    """Save new lines for an account (its username_key) and keep only the newest
    KEEP_LINES."""
    for line in lines:
        session.add(ChatLine(player_key=key, role=line.role, text=line.text))
    session.commit()
    keep = session.exec(
        select(ChatLine.id)
        .where(ChatLine.player_key == key)
        .order_by(col(ChatLine.id).desc())
        .limit(KEEP_LINES)
    ).all()
    if len(keep) == KEEP_LINES:
        session.exec(
            delete(ChatLine).where(
                ChatLine.player_key == key,
                col(ChatLine.id) < min(keep),  # type: ignore[type-var]
            )  # type: ignore[arg-type]
        )
        session.commit()
