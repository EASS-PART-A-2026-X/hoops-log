"""Who is calling, for the rate limits: the connection's address, or a header the host's
proxy writes (CLIENT_IP_HEADER), never a header a caller can fake."""

import pytest
from fastapi import status

from app import security

PASSWORD = "a long enough password"


def attempt(client, ip=None, header="CF-Connecting-IP", **extra):
    headers = {header: ip} if ip is not None else {}
    headers.update(extra)
    return client.post(
        "/auth/login", json={"login": "nobody", "password": PASSWORD}, headers=headers
    )


@pytest.fixture
def two_attempts(monkeypatch):
    """Two login attempts an address, so the third one shows whose budget it is."""
    monkeypatch.setattr(security.login_attempts, "limit", 2)


def test_by_default_a_header_cannot_change_who_is_calling(anon, two_attempts):
    # CLIENT_IP_HEADER is not set: a caller who sends a different address every time
    # still spends ONE budget (the connection's)
    assert attempt(anon, "1.1.1.1").status_code == 401
    assert attempt(anon, "2.2.2.2").status_code == 401
    assert attempt(anon, "3.3.3.3").status_code == status.HTTP_429_TOO_MANY_REQUESTS


def test_with_the_header_named_each_address_has_its_own_budget(
    anon, two_attempts, monkeypatch
):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    assert attempt(anon, "1.1.1.1").status_code == 401
    assert attempt(anon, "1.1.1.1").status_code == 401
    assert attempt(anon, "1.1.1.1").status_code == 429  # this visitor is blocked
    assert attempt(anon, "2.2.2.2").status_code == 401  # another one is not


def test_the_header_name_is_not_case_sensitive(anon, two_attempts, monkeypatch):
    monkeypatch.setenv("CLIENT_IP_HEADER", "CF-Connecting-IP")
    for _ in range(2):
        assert attempt(anon, "1.1.1.1", header="cf-connecting-ip").status_code == 401
    assert attempt(anon, "1.1.1.1", header="CF-CONNECTING-IP").status_code == 429


def test_x_forwarded_for_is_never_used(anon, two_attempts, monkeypatch):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    # a caller may put anything first in X-Forwarded-For: it changes nothing
    for fake in ("5.5.5.5", "6.6.6.6"):
        assert attempt(anon, "9.9.9.9", **{"X-Forwarded-For": fake}).status_code == 401
    assert attempt(anon, "9.9.9.9", **{"X-Forwarded-For": "7.7.7.7"}).status_code == 429


def test_only_the_named_header_counts(anon, two_attempts, monkeypatch):
    monkeypatch.setenv("CLIENT_IP_HEADER", "true-client-ip")
    for ip in ("1.1.1.1", "2.2.2.2"):  # CF-Connecting-IP is not the named header
        assert attempt(anon, ip).status_code == 401
    assert attempt(anon, "3.3.3.3").status_code == 429


@pytest.mark.parametrize(
    "bad", ["", "   ", "not an address", "1.1.1.1, 2.2.2.2", "999.1.1.1"]
)
def test_a_missing_or_invalid_value_falls_back_to_the_connection(
    anon, two_attempts, monkeypatch, bad
):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    assert attempt(anon, bad).status_code == 401
    assert attempt(anon).status_code == 401  # no header at all: the same budget
    assert attempt(anon, "8.8.8.8").status_code == 401  # a real one is separate
    assert attempt(anon, bad).status_code == 429


def test_one_visitor_has_one_budget_however_the_address_is_written(
    anon, two_attempts, monkeypatch
):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    assert attempt(anon, "::1").status_code == 401
    assert attempt(anon, "0:0:0:0:0:0:0:1").status_code == 401
    assert attempt(anon, " ::1 ").status_code == 429


def test_the_failed_login_budget_follows_the_visitor_too(anon, monkeypatch):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    monkeypatch.setattr(security.login_failures, "limit", 2)
    for _ in range(2):
        assert attempt(anon, "1.1.1.1").status_code == 401
    assert attempt(anon, "1.1.1.1").status_code == 429
    assert attempt(anon, "2.2.2.2").status_code == 401  # not locked out by the first


def test_an_invalid_value_is_counted_against_the_connection_itself(
    anon, two_attempts, monkeypatch
):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    assert attempt(anon, "garbage").status_code == 401  # counted for the connection...
    monkeypatch.delenv("CLIENT_IP_HEADER")
    assert attempt(anon).status_code == 401  # ...which is what a plain call is too
    assert attempt(anon).status_code == 429  # so the two shared one budget
