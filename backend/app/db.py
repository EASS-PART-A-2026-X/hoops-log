import os
from collections.abc import Iterator
from pathlib import Path
from typing import Annotated

from fastapi import Depends
from sqlalchemy import Engine, inspect, text
from sqlmodel import Session, SQLModel, create_engine

import app.users  # noqa: F401  (registers the account tables before create_all)

DATABASE_URL = os.getenv("DATABASE_URL", "sqlite:///./data/app.db")


def normalize_url(url: str) -> str:
    """Make a database address the way this app wants it.

    Hosts such as Neon hand out `postgresql://...` (older ones `postgres://...`).
    SQLAlchemy would open that with a driver this app does not install, so the driver
    it does install, psycopg 3, is named. Every other address (SQLite, or one that
    already names its driver) stays as it is.
    """
    for plain in ("postgres://", "postgresql://"):
        if url.startswith(plain):
            return "postgresql+psycopg://" + url[len(plain) :]
    return url


def make_engine(url: str) -> Engine:
    url = normalize_url(url)
    if url.startswith("sqlite"):
        # FastAPI runs sync routes in a thread pool, and SQLite refuses cross-thread
        # use by default.
        return create_engine(url, connect_args={"check_same_thread": False})
    # A server database that sleeps when idle (Neon stops after 5 minutes) drops the
    # connections the pool kept: test each one before use, and replace old ones.
    # connect_timeout: a sleeping compute needs a moment to wake; a dead one should fail
    # in seconds, not hang a request until the browser gives up.
    return create_engine(
        url,
        pool_pre_ping=True,
        pool_recycle=300,
        connect_args={"connect_timeout": 15},
    )


engine = make_engine(DATABASE_URL)


def create_db_and_tables() -> None:
    if engine.url.get_backend_name() == "sqlite":
        db_file = engine.url.database  # e.g. "./data/app.db"; None for in-memory
        if db_file:
            Path(db_file).parent.mkdir(parents=True, exist_ok=True)
    SQLModel.metadata.create_all(engine)
    add_owner_column(engine)


def add_owner_column(engine: Engine) -> None:
    """Databases made before accounts existed have no `shot.owner_id`: add it.

    `create_all` only makes missing tables, it never changes one that exists.
    """
    if "owner_id" in {col["name"] for col in inspect(engine).get_columns("shot")}:
        return
    # Postgres can say "if not exists", so two servers starting at once on a hosted
    # database do not fail each other; SQLite has no such form for a column and, being a
    # file used by one process, does not need it.
    guard = "IF NOT EXISTS " if engine.url.get_backend_name() != "sqlite" else ""
    with engine.begin() as connection:
        connection.execute(
            text(
                f"ALTER TABLE shot ADD COLUMN {guard}owner_id INTEGER "
                "REFERENCES account(id)"
            )
        )
        connection.execute(
            text(f"CREATE INDEX {guard}ix_shot_owner_id ON shot (owner_id)")
        )


def get_session() -> Iterator[Session]:
    with Session(engine) as session:
        yield session  # tests swap in an in-memory session via app.dependency_overrides


SessionDep = Annotated[Session, Depends(get_session)]
