# syntax=docker/dockerfile:1
# Base images are pinned by digest (the tag says what it is, the digest says exactly which build): a
# new upstream build of these images cannot change what is deployed. To update one: get the new digest
# with `docker buildx imagetools inspect <tag> --format '{{.Manifest.Digest}}'` (the multi-platform
# index digest), change it EVERYWHERE the image is pinned (python and uv appear in both backend/ and
# ai-service/; uv only as `COPY --from`), rebuild and run scripts/compose_check.py. Whether a pin is
# still the tag's build, and whether its digest exists: `python3 scripts/pin_check.py`.
FROM python:3.14-slim@sha256:f57c4c23b985d95deea5bc5249e2f9c8a512b4cc9d5d3fd31900cbd2f5f0a604
COPY --from=ghcr.io/astral-sh/uv:0.13.1@sha256:4a1f3666816dafadd20ceb71eac9a7d56d7ef30279f7d64048519ab901ada336 /uv /uvx /bin/
ENV UV_COMPILE_BYTECODE=1 \
    UV_LINK_MODE=copy \
    UV_NO_DEV=1 \
    UV_PYTHON_DOWNLOADS=0 \
    PYTHONUNBUFFERED=1
WORKDIR /app
# 1) Dependencies only: cached until uv.lock changes.
RUN --mount=type=cache,target=/root/.cache/uv \
    --mount=type=bind,source=uv.lock,target=uv.lock \
    --mount=type=bind,source=pyproject.toml,target=pyproject.toml \
    uv sync --locked --no-install-project
# 2) Application code.
COPY . /app
RUN --mount=type=cache,target=/root/.cache/uv \
    uv sync --locked
# 3) Never run as root. /app/data holds the SQLite volume.
RUN useradd --create-home --uid 10001 appuser \
    && mkdir -p /app/data && chown appuser /app/data
USER appuser
ENV PATH="/app/.venv/bin:$PATH"
EXPOSE 8000
# A host may choose the port with PORT (Render does: 10000); without it, 8000. `exec` keeps
# the server as the main process, so it receives the stop signal.
CMD ["sh", "-c", "exec fastapi run app/main.py --host 0.0.0.0 --port ${PORT:-8000}"]
