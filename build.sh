#!/bin/zsh
# build.sh          compila o motor para web/bingo.wasm
# build.sh test     todos os testes automáticos
# build.sh serve    orquestrador e páginas em http://0.0.0.0:8787
# build.sh ios      build/Bingo.ipa sem assinatura (o AltStore assina ao instalar)
set -e; cd ${0:A:h}
wasm() {
  (cd core && cargo build -q --release --target wasm32-unknown-unknown)
  cp core/target/wasm32-unknown-unknown/release/bingo_core.wasm web/bingo.wasm
}
case ${1:-wasm} in
  wasm) wasm ;;
  test) wasm; (cd core && cargo test -q) & a=$!; (cd server && cargo test -q && cargo build -q --release) & b=$!; wait $a; wait $b; (cd e2e && npm test) ;;
  serve) wasm; cd server; exec cargo run -q --release -- ${2:-0.0.0.0:8787} ../web ;;
  ios) wasm; exec ios/build.sh ${@:2} ;;
  *) sed -n 2,5p $0 ;;
esac
