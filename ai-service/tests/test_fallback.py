"""The model chain: AI_MODEL='a,b,c' asks the next model when one fails at the provider.

Scripted fake models only: nothing is called for real and nothing really waits.
"""

import pytest
from pydantic_ai import ModelResponse, ToolCallPart
from pydantic_ai.exceptions import (
    ModelAPIError,
    ModelQuotaExceededError,
    ModelRateLimitError,
    ModelRequestTimeout,
)
from pydantic_ai.models.fallback import FallbackModel
from pydantic_ai.models.function import AgentInfo, FunctionModel

from app.agent import build_agent, model_chain
from app.routers import chat as chat_router

GOOD = {"reply": "Got it: one shot. Tap Save to log it.", "proposals": []}
BODY = {
    "messages": [{"role": "user", "text": "how am I doing?"}],
    "today": "2026-11-20",
}


def post(client):
    return client.post("/chat", json=BODY)


def scripted(*outcomes, name="m"):
    """A fake model doing `outcomes` in order (an exception is raised, a dict answers),
    repeating the last. Returns the model and the list of its calls."""
    calls: list[int] = []

    def model(messages, info: AgentInfo) -> ModelResponse:
        calls.append(len(calls) + 1)
        outcome = outcomes[min(len(calls), len(outcomes)) - 1]
        if isinstance(outcome, Exception):
            raise outcome
        return ModelResponse(parts=[ToolCallPart(info.output_tools[0].name, outcome)])

    return FunctionModel(model, model_name=name), calls


def limited(wait_text="Please try again in 3s."):
    return ModelRateLimitError("m", f"status_code: 429, {wait_text}")


@pytest.fixture
def waits(monkeypatch):
    seen: list[float] = []

    async def fake_sleep(seconds: float) -> None:
        seen.append(seconds)

    monkeypatch.setattr(chat_router, "_sleep", fake_sleep)
    return seen


# --- reading the setting ---


def test_model_chain_splits_trims_and_skips_empty_parts():
    assert model_chain("a") == ["a"]
    assert model_chain(" a , b,, c ") == ["a", "b", "c"]
    assert model_chain("") == []


def test_a_chain_is_built_with_the_right_settings_per_model(monkeypatch):
    monkeypatch.setenv("GROQ_API_KEY", "test-key-not-real")
    agent = build_agent("groq:openai/gpt-oss-120b, groq:llama-3.3-70b-versatile")
    chain = agent.model
    assert isinstance(chain, FallbackModel)
    first, second = chain.models
    assert first.model_name == "openai/gpt-oss-120b"
    assert second.model_name == "llama-3.3-70b-versatile"
    # Only a model that thinks gets the reasoning setting (a plain one would refuse it).
    assert first.settings["groq_reasoning_effort"] == "low"
    assert "groq_reasoning_effort" not in second.settings
    assert first.settings["max_retries"] == second.settings["max_retries"] == 0


def test_one_name_is_still_a_plain_name():
    assert build_agent("test").model == "test"


def test_a_chain_with_a_missing_key_is_503_at_once(client, monkeypatch):
    monkeypatch.setenv(
        "AI_MODEL", "groq:openai/gpt-oss-120b,groq:llama-3.3-70b-versatile"
    )
    response = post(client)
    assert response.status_code == 503
    assert response.json()["detail"] == "The AI model is not set up correctly."


def test_health_shows_the_whole_chain(client, monkeypatch):
    monkeypatch.setenv("AI_MODEL", "groq:a,groq:b")
    assert client.get("/health").json()["model"] == "groq:a,groq:b"


# --- the chain at work ---


@pytest.mark.parametrize(
    "first_error",
    [
        limited(),
        ModelQuotaExceededError("m", "out of quota"),
        ModelAPIError("m", "server error"),
        ModelRequestTimeout("m", 30.0),
    ],
)
def test_the_next_model_answers_when_the_first_fails(client, use_model, first_error):
    first, first_calls = scripted(first_error, name="first")
    second, second_calls = scripted(GOOD, name="second")
    with use_model(FallbackModel(first, second)):
        response = post(client)
    assert response.status_code == 200
    assert response.json()["reply"] == GOOD["reply"]
    assert response.json()["model"] == "second"  # the model that REALLY answered
    assert (len(first_calls), len(second_calls)) == (1, 1)


def test_the_first_model_answers_alone_when_it_is_fine(client, use_model):
    first, _ = scripted(GOOD, name="first")
    second, second_calls = scripted(GOOD, name="second")
    with use_model(FallbackModel(first, second)):
        response = post(client)
    assert response.json()["model"] == "first"
    assert second_calls == []


def test_all_models_rate_limited_is_one_visible_wait_then_the_chain_is_asked_again(
    client, use_model, waits
):
    first, first_calls = scripted(limited("Please try again in 3s."), GOOD, name="a")
    second, second_calls = scripted(limited("Please try again in 8s."), GOOD, name="b")
    with use_model(FallbackModel(first, second)):
        response = post(client)
    assert response.status_code == 200
    assert response.json()["model"] == "a"
    assert waits == [3.5]  # the soonest of 3 s and 8 s, plus the margin
    assert (len(first_calls), len(second_calls)) == (2, 1)


def test_all_models_rate_limited_for_long_is_a_429_without_waiting(
    client, use_model, waits
):
    first, _ = scripted(limited("Please try again in 14m22.5s."), name="a")
    second, _ = scripted(limited("Please try again in 20m."), name="b")
    with use_model(FallbackModel(first, second)):
        response = post(client)
    assert response.status_code == 429
    assert waits == []


def test_a_rate_limit_among_other_failures_is_still_429(client, use_model, waits):
    first, _ = scripted(ModelAPIError("m", "boom"), name="a")
    second, _ = scripted(limited("Please try again in 14m."), name="b")
    with use_model(FallbackModel(first, second)):
        response = post(client)
    assert response.status_code == 429
    assert waits == []


def test_all_models_timing_out_is_504(client, use_model):
    first, _ = scripted(ModelRequestTimeout("a", 30.0), name="a")
    second, _ = scripted(ModelRequestTimeout("b", 30.0), name="b")
    with use_model(FallbackModel(first, second)):
        assert post(client).status_code == 504


def test_all_models_broken_is_502_without_leaking_details(client, use_model):
    first, _ = scripted(ModelAPIError("a", "secret sk-abc one"), name="a")
    second, _ = scripted(ModelAPIError("b", "secret sk-abc two"), name="b")
    with use_model(FallbackModel(first, second)):
        response = post(client)
    assert response.status_code == 502
    assert response.json() == {"detail": "The AI model could not give a usable answer."}
    assert "sk-abc" not in response.text
