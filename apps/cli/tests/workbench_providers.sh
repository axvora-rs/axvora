#!/usr/bin/env bash
# Opt-in. Use only disposable local containers, never caller-supplied database URLs.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../../.." && pwd)
cli=${AXVORA_CLI:-"$root/axvora/target/debug/axvora"}
[[ -x "$cli" ]] || { echo "Build axvora-cli with --all-features first" >&2; exit 1; }
endpoint=$(docker context inspect --format '{{.Endpoints.docker.Host}}')
[[ "${DOCKER_HOST:-$endpoint}" == unix://* ]] || { echo "Local Docker socket required" >&2; exit 1; }
umask 077
dir=$(mktemp -d)
cd "$dir"
ids=()
cleanup() {
  for container in "${ids[@]:-}"; do
    if [[ -n "$container" ]]; then docker stop -t 3 "$container" >/dev/null || echo "Check container $container" >&2; fi
  done
  rm -f "$dir/axvora.toml"
  rmdir "$dir"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
launch() {
  local port=$1
  shift
  id=$(docker run --pull=never --rm -d -p "127.0.0.1::$port" "$@")
  ids+=("$id")
  mapped=$(docker port "$id" "$port/tcp" | cut -d: -f2)
}
password=$(openssl rand -hex 18)
export POSTGRES_PASSWORD=$password MYSQL_ROOT_PASSWORD=$password MYSQL_PASSWORD=$password
export MARIADB_ROOT_PASSWORD=$password MARIADB_PASSWORD=$password
launch 5432 -e POSTGRES_PASSWORD -e POSTGRES_DB=ax_test postgres:17-alpine
pg=$id
export AXVORA_TEST_POSTGRES_URL="postgres://postgres:$password@127.0.0.1:$mapped/ax_test"
launch 3306 -e MYSQL_ROOT_PASSWORD -e MYSQL_DATABASE=ax_test -e MYSQL_USER=workbench -e MYSQL_PASSWORD mysql:8.4
my=$id
export AXVORA_TEST_MYSQL_URL="mysql://workbench:$password@127.0.0.1:$mapped/ax_test"
launch 3306 -e MARIADB_ROOT_PASSWORD -e MARIADB_DATABASE=ax_test -e MARIADB_USER=workbench -e MARIADB_PASSWORD mariadb:11.4
ma=$id
export AXVORA_TEST_MARIADB_URL="mariadb://workbench:$password@127.0.0.1:$mapped/ax_test"
launch 1025 -p 127.0.0.1::8025 axllent/mailpit:v1.22
export AXVORA_TEST_SMTP_PORT=$mapped AXVORA_TEST_MYSQL_TLS=required AXVORA_ENV=test
mail_port=$(docker port "$id" 8025/tcp | cut -d: -f2)
cat >axvora.toml <<'CONFIG'
[application]
name="test-app"
environment="test"
[databases.pg]
url="${AXVORA_TEST_POSTGRES_URL}"
tls_mode="disabled"
[databases.my]
url="${AXVORA_TEST_MYSQL_URL}"
tls_mode="require"
[databases.ma]
url="${AXVORA_TEST_MARIADB_URL}"
tls_mode="disabled"
CONFIG
for db in pg my ma; do
  for ((attempt=0;attempt<45;attempt++)); do
    if "$cli" db health "$db" >/dev/null 2>&1; then break; fi
    sleep 1
  done
  "$cli" db health "$db"
done
sql="CREATE TABLE samples (id INT PRIMARY KEY, label VARCHAR(250)); INSERT INTO samples VALUES(1,'first'),(2,'second');"
docker exec "$pg" psql -U postgres -d ax_test -c "$sql"
export MYSQL_PWD=$password
docker exec -e MYSQL_PWD "$my" mysql -uworkbench ax_test -e "$sql"
docker exec -e MYSQL_PWD "$ma" mariadb -uworkbench ax_test -e "$sql"
for db in pg my ma; do
  "$cli" db schema "$db" --json | python3 -c 'import json,sys; assert json.load(sys.stdin)["tables"][0]["name"]=="samples"'
  "$cli" db rows "$db" --table samples --limit 1 --offset 1 --json | python3 -c 'import json,sys; assert json.load(sys.stdin)["rows"]==[{"id":"2","label":"second"}]'
  "$cli" db rows "$db" --table samples --filter label=first --json | python3 -c 'import json,sys; assert json.load(sys.stdin)["rows"]==[{"id":"1","label":"first"}]'
done
cd "$root"
cargo test --manifest-path "$root/enterprise/Cargo.toml" --locked -p axvora-notifications --features smtp --test smtp_live -- --ignored --test-threads=1
curl --noproxy '*' -fsS --max-time 5 "http://127.0.0.1:$mail_port/api/v1/messages" | python3 -c 'import json,sys; assert json.load(sys.stdin)["messages"][0]["Subject"]=="AXVORA synthetic provider check"'
cd "$root"
cargo test --manifest-path "$root/data/Cargo.toml" --locked -p axvora-db --features postgres,mysql,migrations --test relational -- --ignored --test-threads=1
