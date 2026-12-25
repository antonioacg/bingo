#!/bin/zsh
# Roda cada teste em seu processo, cinco por vez: cada um abre dois navegadores, e com todos juntos os prazos estouram.
cd ${0:A:h}; out=$(mktemp -d); fail=0; pids=()
names=("${(@f)$(sed -nE 's/^test\("([^"]+)".*/\1/p' bingo.test.js)}")
for i in {1..$#names}; do
  while on=(${(M)jobstates:#running*}); (( $#on >= 5 )); do sleep .2; done
  PLAYWRIGHT_BROWSERS_PATH=0 node --test --test-force-exit --test-name-pattern "^$names[i]$" bingo.test.js > $out/$i 2>&1 & pids+=($!)
done
for i in {1..$#names}; do wait $pids[i] && print "ok    $names[i]" || { fail=1; print "FALHA $names[i]"; rg -v '^(ℹ|$)' $out/$i | head -${LINES_ON_FAIL:-30}; }; done
exit $fail
