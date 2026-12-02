"""How the database address is read: SQLite as before, Postgres from a host (Neon)."""

import pytest
from sqlalchemy.pool import QueuePool

from app.db import make_engine, normalize_url


@pytest.mark.parametrize(
    ("given", "expected"),
    [
        ("postgresql://u:p@host/db", "postgresql+psycopg://u:p@host/db"),
        ("postgres://u:p@host/db", "postgresql+psycopg://u:p@host/db"),
        (
            "postgresql://u:p@ep-x.eu-central-1.aws.neon.tech/db?sslmode=require",
            "postgresql+psycopg://u:p@ep-x.eu-central-1.aws.neon.tech/db?sslmode=require",
        ),
        ("postgresql+psycopg://u:p@host/db", "postgresql+psycopg://u:p@host/db"),
        ("sqlite:///./data/app.db", "sqlite:///./data/app.db"),
        ("sqlite://", "sqlite://"),
    ],
)
def test_the_address_names_the_installed_driver(given, expected):
    assert normalize_url(given) == expected


def test_only_the_start_of_the_address_is_rewritten():
    # a password or a database name that happens to contain the word stays as it is
    url = "postgresql://u:postgresql://@host/postgres://db"
    assert (
        normalize_url(url) == "postgresql+psycopg://u:postgresql://@host/postgres://db"
    )


def test_sqlite_keeps_the_thread_setting(tmp_path):
    engine = make_engine(f"sqlite:///{tmp_path}/x.db")
    assert engine.url.get_backend_name() == "sqlite"
    with engine.connect() as connection:  # a thread other than the creator's may use it
        assert connection.exec_driver_sql("select 1").scalar() == 1
    engine.dispose()


def test_a_server_database_checks_connections_before_use():
    # nothing is opened here: the engine only remembers its settings until it is used
    engine = make_engine("postgresql://u:p@host/db")
    assert engine.url.drivername == "postgresql+psycopg"
    assert isinstance(engine.pool, QueuePool)
    assert engine.pool._pre_ping is True
    assert engine.pool._recycle == 300
    engine.dispose()


def opened_with(engine, monkeypatch):
    """The keyword settings the database driver is asked to connect with."""
    seen: dict = {}

    def fake_connect(*args, **kwargs):
        seen.update(kwargs)
        raise RuntimeError("stop: nothing is really opened")

    monkeypatch.setattr(engine.dialect.dbapi, "connect", fake_connect)
    with pytest.raises(Exception, match="nothing is really opened"):
        engine.connect()
    engine.dispose()
    return seen


def test_a_server_database_gets_a_connect_timeout_and_no_sqlite_setting(monkeypatch):
    engine = make_engine("postgresql://u:p@host/db?sslmode=require")
    options = opened_with(engine, monkeypatch)
    assert options["connect_timeout"] == 15
    assert "check_same_thread" not in options  # a SQLite-only setting
    assert options["sslmode"] == "require"  # the host's own settings are kept
    assert engine.url.query == {"sslmode": "require"}


def test_sqlite_gets_the_thread_setting_and_no_timeout(tmp_path, monkeypatch):
    engine = make_engine(f"sqlite:///{tmp_path}/x.db")
    options = opened_with(engine, monkeypatch)
    assert options["check_same_thread"] is False
    assert "connect_timeout" not in options
