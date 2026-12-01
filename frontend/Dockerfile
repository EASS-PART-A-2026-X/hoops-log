# syntax=docker/dockerfile:1
# Base images are pinned by digest (the tag says what it is, the digest says exactly which build):
# a new upstream build cannot change what is deployed. To update: `docker pull <tag>`, copy the new
# digest from `docker inspect --format '{{index .RepoDigests 0}}' <tag>`, rebuild and run scripts/compose_check.py.
# Stage 1: build the static site. VITE_BACKEND_URL is baked in at build time and is the
# address the USER'S BROWSER uses to reach the backend (not a name inside the Compose network).
FROM node:24-alpine@sha256:da569d43a16b0fb87cfd57abdbf55e8bf7175a19683ebca4328bbddb68061a4c AS build
WORKDIR /app
COPY package.json package-lock.json .npmrc ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY . .
ARG VITE_BACKEND_URL=http://localhost:8000
ENV VITE_BACKEND_URL=$VITE_BACKEND_URL
RUN npm run build

# Stage 2: serve it. No Node at run time, and nginx runs as a non-root user.
FROM nginxinc/nginx-unprivileged:stable-alpine@sha256:f5116ed4606f3eb015dd4a8e28cb9b351476dc0ad4bc6e9f93b19cec130cdf03
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /app/dist /usr/share/nginx/html
EXPOSE 8080
