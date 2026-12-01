import logging
import os
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI

from app.routers import chat, health

# The server shows warnings and errors by default; this service also says what each
# request cost.
_log = logging.getLogger("app")
if not _log.handlers:
    _handler = logging.StreamHandler()
    _fmt = "%(levelname)s:     %(name)s: %(message)s"
    _handler.setFormatter(logging.Formatter(_fmt))
    _log.addHandler(_handler)
_log.setLevel(logging.INFO)


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    # On a public host, a missing token would leave the model's quota open to anyone who
    # finds the address: with AI_REQUIRE_TOKEN set, refuse to start without one.
    if chat.token_required() and not os.environ.get("AI_SERVICE_TOKEN", "").strip():
        raise RuntimeError(
            "AI_REQUIRE_TOKEN is set but AI_SERVICE_TOKEN is empty: "
            "set the token (the same value the backend sends) or unset AI_REQUIRE_TOKEN"
        )
    yield


app = FastAPI(
    lifespan=lifespan,
    title="Hoops Log AI service",
    version="0.1.0",
    description=(
        "Deni's brain: answers a player's chat messages about their own numbers "
        "and proposes the shots they describe. "
        "It never saves anything: the backend owns all stored data."
    ),
)
app.include_router(health.router)
app.include_router(chat.router)
