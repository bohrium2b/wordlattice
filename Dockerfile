FROM rust:bookworm AS builder

WORKDIR /src

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        pkg-config \
        libx11-dev \
        libxkbcommon-dev \
        libwayland-dev \
        libxcursor-dev \
        libxext-dev \
        libxi-dev \
        libxrandr-dev \
        libxcb1-dev \
    && rm -rf /var/lib/apt/lists/*

COPY . .

RUN cargo build --release --locked -p wordapp --bin wordlattice

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        libegl1 \
        libgl1 \
        libwayland-client0 \
        libwayland-cursor0 \
        libwayland-egl1 \
        libx11-6 \
        libxcb1 \
        libxcursor1 \
        libxext6 \
        libxi6 \
        libxkbcommon-x11-0 \
        libxkbcommon0 \
        libxrandr2 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /src/target/release/wordlattice /usr/local/bin/wordlattice

ENTRYPOINT ["wordlattice"]
