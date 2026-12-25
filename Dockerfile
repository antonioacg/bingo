# Orquestrador e páginas em uma imagem só, sem sistema operacional.
# Compila na arquitetura de quem constrói e gera binário para a de destino.
FROM --platform=$BUILDPLATFORM rust:1.97-slim AS build
ARG TARGETARCH
WORKDIR /src
RUN rustup target add wasm32-unknown-unknown x86_64-unknown-linux-musl aarch64-unknown-linux-musl
ENV CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
COPY core core
RUN cd core && cargo build --locked --release --target wasm32-unknown-unknown
COPY server server
RUN case $TARGETARCH in arm64) t=aarch64 ;; amd64) t=x86_64 ;; esac && cd server \
 && cargo build --locked --release --target $t-unknown-linux-musl \
 && cp target/$t-unknown-linux-musl/release/bingo-server /bingo-server
COPY web /web
RUN cp core/target/wasm32-unknown-unknown/release/bingo_core.wasm /web/bingo.wasm

FROM scratch
COPY --from=build /bingo-server /bingo-server
COPY --from=build /web /web
USER 65534:65534
EXPOSE 8080
ENTRYPOINT ["/bingo-server", "0.0.0.0:8080", "/web"]
