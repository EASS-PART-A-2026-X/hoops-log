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


@pytest.mark.parametrize(
    "same",
    [
        ["1.2.3.4", "::ffff:1.2.3.4", "::FFFF:1.2.3.4"],  # IPv4 and IPv4-mapped IPv6
        [
            "2001:db8:1:2::1",
            "2001:db8:1:2:ffff:ffff:ffff:ffff",
            "2001:DB8:1:2::9",
        ],  # one /64
    ],
)
def test_the_same_visitor_in_different_spellings_has_one_budget(
    anon, monkeypatch, same
):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    monkeypatch.setattr(security.login_attempts, "limit", len(same))
    for ip in same:
        assert attempt(anon, ip).status_code == 401
    for ip in same:
        assert attempt(anon, ip).status_code == 429, ip


def test_other_networks_are_other_visitors(anon, two_attempts, monkeypatch):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    for ip in ("2001:db8:1:2::1", "2001:db8:1:2::2"):
        assert attempt(anon, ip).status_code == 401
    assert attempt(anon, "2001:db8:1:2::3").status_code == 429  # the same /64
    assert attempt(anon, "2001:db8:1:3::1").status_code == 401  # the next /64
    assert attempt(anon, "1.2.3.4").status_code == 401  # and an IPv4 one


@pytest.mark.parametrize("scoped", ["fe80::1%eth0", "fe80::1%1", "::1%x"])
def test_an_address_with_a_scope_id_is_refused_not_a_new_key(
    anon, two_attempts, monkeypatch, scoped
):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    # unlimited distinct scope ids must not give unlimited budgets: all fall back
    for n in range(2):
        assert attempt(anon, f"{scoped}{n}").status_code == 401
    assert attempt(anon, f"{scoped}9").status_code == 429


def test_x_forwarded_for_does_not_help_when_the_header_is_unset_or_invalid(
    anon, two_attempts, monkeypatch
):
    # nothing named: a caller's X-Forwarded-For changes nothing
    for fake in ("5.5.5.5", "6.6.6.6"):
        assert attempt(anon, None, **{"X-Forwarded-For": fake}).status_code == 401
    assert attempt(anon, None, **{"X-Forwarded-For": "7.7.7.7"}).status_code == 429


def test_x_forwarded_for_does_not_help_when_the_named_header_is_invalid(
    anon, two_attempts, monkeypatch
):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    for fake in ("5.5.5.5", "6.6.6.6"):
        assert attempt(anon, "garbage", **{"X-Forwarded-For": fake}).status_code == 401
    assert attempt(anon, None, **{"X-Forwarded-For": "7.7.7.7"}).status_code == 429


def test_a_setting_of_only_spaces_means_not_set(
    anon, two_attempts, monkeypatch, caplog
):
    from app.routers import auth

    auth._warned.clear()
    monkeypatch.setenv("CLIENT_IP_HEADER", "   ")
    with caplog.at_level("WARNING"):
        assert attempt(anon, "1.1.1.1").status_code == 401
        assert attempt(anon, "2.2.2.2").status_code == 401
        assert attempt(anon, "3.3.3.3").status_code == 429  # the header was ignored
    # "not set" means no complaint either: a blank setting is not a wrong setting
    assert not [r for r in caplog.records if "CLIENT_IP_HEADER" in r.getMessage()]


def test_sign_up_limits_follow_the_visitor_too(anon, monkeypatch):
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    monkeypatch.setattr(security.register_attempts, "limit", 1)

    def sign_up(ip, n):
        body = {
            "email": f"u{n}@example.com",
            "username": f"user{n}",
            "password": PASSWORD,
            "password_confirm": PASSWORD,
        }
        return anon.post("/auth/register", json=body, headers={"CF-Connecting-IP": ip})

    assert sign_up("1.1.1.1", 1).status_code == 201
    assert sign_up("1.1.1.1", 2).status_code == 429  # this visitor used theirs
    assert sign_up("2.2.2.2", 3).status_code == 201  # another visitor did not


def test_a_wrong_setting_is_logged_once(anon, two_attempts, monkeypatch, caplog):
    from app.routers import auth

    auth._warned.clear()
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    with caplog.at_level("WARNING"):
        attempt(anon)  # the header is missing
        attempt(anon)
        attempt(anon, "garbage")  # the header holds no address
    messages = [
        r.getMessage() for r in caplog.records if "CLIENT_IP_HEADER" in r.getMessage()
    ]
    assert len(messages) == 2  # one per kind of problem, not one per request
    assert any("no 'cf-connecting-ip' header" in m for m in messages)
    assert any("does not hold an IP address" in m for m in messages)


def test_a_working_setting_logs_nothing(anon, two_attempts, monkeypatch, caplog):
    from app.routers import auth

    auth._warned.clear()
    monkeypatch.setenv("CLIENT_IP_HEADER", "cf-connecting-ip")
    with caplog.at_level("WARNING"):
        attempt(anon, "1.1.1.1")
    assert not [r for r in caplog.records if "CLIENT_IP_HEADER" in r.getMessage()]


def test_the_connections_own_address_is_normalised_the_same_way(anon, two_attempts):
    from fastapi.testclient import TestClient

    from app.main import app

    one = TestClient(app, client=("9.9.9.9", 1111))
    mapped = TestClient(app, client=("::ffff:9.9.9.9", 2222))
    other = TestClient(app, client=("8.8.8.8", 3333))
    assert attempt(one).status_code == 401
    assert attempt(mapped).status_code == 401  # the same visitor
    assert attempt(one).status_code == 429
    assert attempt(other).status_code == 401  # a different one
