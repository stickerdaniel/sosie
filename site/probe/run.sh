set -u
export WRANGLER_SEND_METRICS=false
export PATH=$PWD/node_modules/.bin:$PATH
git fetch -q --depth=1 origin main
run() {
  name=$1
  bun run build > /tmp/build-$name.log 2>&1 || { echo "$name build failed"; tail -20 /tmp/build-$name.log; return; }
  bun tests/stage.ts
  (wrangler pages dev .pages --ip 127.0.0.1 --port 8788 --show-interactive-dev-session=false > /tmp/w-$name.log 2>&1 &)
  until curl -sf -o /dev/null http://127.0.0.1:8788/; do sleep 1; done
  ls .pages/fonts | tr '\n' ' '; echo
  node probe/probe.mjs http://127.0.0.1:8788/ 5 $name 2>&1 | grep -E "^$name"
  pkill -f "[w]rangler pages"; sleep 3
}
main() { git checkout -q FETCH_HEAD -- ../site/src ../site/plugins ../site/scripts ../site/static ../site/renders.lock.json ../tools/slots.mjs; rm -f static/fonts/*-ascii-*.woff2; run $1; git checkout -q HEAD -- ..; rm -f static/fonts/*-latin-*.woff2; }
main main-1
run final-1
main main-2
run final-2
