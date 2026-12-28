# Djer in the browser, for umbrelOS and other Linux servers.
FROM rust:1-trixie AS build
WORKDIR /djer
COPY assets assets
COPY src src
COPY server server
RUN cd server && cargo test --release --locked && cargo build --release --locked

FROM denoland/deno:bin AS deno

FROM debian:trixie-slim
LABEL org.opencontainers.image.source="https://github.com/TheWasabiBG/Dj-er" \
      org.opencontainers.image.description="Download music and videos, and find each song's tempo and key" \
      org.opencontainers.image.licenses="MIT"
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates ffmpeg python3 python3-mutagen tini tzdata && rm -rf /var/lib/apt/lists/*
COPY --from=deno /deno /usr/local/bin/deno
# The Python version, because the other one leaves its unpacked files behind when it is stopped.
ADD --chmod=755 https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp /opt/yt-dlp
RUN mkdir /data /downloads && chown 1000:1000 /data /downloads
COPY --from=build /djer/server/target/release/djer-server /usr/local/bin/djer-server
USER 1000:1000
ENV HOME=/tmp
EXPOSE 8080
VOLUME ["/data", "/downloads"]
ENTRYPOINT ["tini", "--", "djer-server"]
