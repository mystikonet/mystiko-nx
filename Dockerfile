FROM debian:trixie-slim AS base
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libssl3t64 \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app

FROM base AS account
COPY dist/mystiko-account /app/mystiko-account
ENV MYSTIKO_ACCOUNT_LISTEN=0.0.0.0:8080
EXPOSE 8080/tcp
ENTRYPOINT ["/app/mystiko-account"]

FROM base AS dauth
COPY dist/mystiko-dauth /app/mystiko-dauth
ENV MYSTIKO_DAUTH_LISTEN=0.0.0.0:8081
EXPOSE 8081/tcp
ENTRYPOINT ["/app/mystiko-dauth"]
