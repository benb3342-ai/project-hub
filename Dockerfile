# Builds Project Hub into an image that holds the program and nothing else.

FROM node:22-alpine AS web
WORKDIR /build
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1-alpine AS server
WORKDIR /build
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY --from=web /build/dist ./web/dist
RUN cargo build --release --locked && mkdir /data

FROM scratch
COPY --from=server /build/target/release/project-hub /project-hub
COPY --from=server --chown=1000:1000 /data /data
COPY LICENSE /LICENSE
USER 1000:1000
VOLUME /data
EXPOSE 8080
# There is no /tmp here, so SQLite keeps its working files beside the data.
ENV SQLITE_TMPDIR=/data
ENTRYPOINT ["/project-hub", "--data", "/data", "--listen", "0.0.0.0:8080"]
CMD ["serve"]
