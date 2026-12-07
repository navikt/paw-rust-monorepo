# List directory tree (folders only, git-tracked)
list-folders:
    tree --gitignore -d

# List directory tree (with files, git-tracked)
list:
    tree --gitignore

# List directory tree for a specific app  (e.g. just list-app utgang)
list-app app:
    tree --gitignore app/{{ app }}

# List all public functions across all lib crates (uses rustdoc JSON — nightly required)
lib-api:
    #!/usr/bin/env bash
    for dir in lib/*/; do
        pkg=$(basename "$dir")
        cargo +nightly rustdoc -q -p "$pkg" -- -Z unstable-options --output-format json 2>/dev/null
        json="target/doc/${pkg}.json"
        [ -f "$json" ] || continue
        python3 .just/lib_api.py "$pkg" "$json"
    done

# Show available apps (discovered from app/ directory)
apps:
    @ls -1 app/

# Build workspace or a specific app  (e.g. just build utgang)
build app="":
    cargo build {{ if app == "" { "--workspace" } else { "-p " + app } }}

# Clean workspace
clean:
    cargo clean

# Quick check without full compilation  (e.g. just check utgang)
check app="":
    cargo check {{ if app == "" { "--workspace" } else { "-p " + app } }}

# Run tests for workspace or a specific app  (e.g. just test utgang)
test app="":
    cargo nextest run {{ if app == "" { "--workspace" } else { "-p " + app } }}

# Run clippy lints  (e.g. just clippy utgang)
clippy app="":
    cargo clippy {{ if app == "" { "--workspace" } else { "-p " + app } }} -- -D warnings

# Format all code
fmt:
    cargo fmt --all

# Check formatting without modifying files
fmt-check:
    cargo fmt --all -- --check

# Full CI gate: fmt-check + clippy + test
ci: fmt-check clippy test

# Start local mock services (OAuth2 server, WireMock)
mocks-up:
    docker compose -f docker/mocks/docker-compose.yaml up -d

# Stop local mock services
mocks-stop:
    docker compose -f docker/mocks/docker-compose.yaml stop

# Remove local mock services
mocks-down:
    docker compose -f docker/mocks/docker-compose.yaml down -v

# Start local Postgres
postgres-up:
    docker compose -f docker/postgres/docker-compose.yaml up -d

# Stop local Postgres
postgres-stop:
    docker compose -f docker/postgres/docker-compose.yaml stop

# Remove local Postgres
postgres-down:
    docker compose -f docker/postgres/docker-compose.yaml down -v

# Start local Kafka + Schema Registry + UI
kafka-up:
    docker compose -f docker/kafka/docker-compose.yaml up -d

# Stop local Kafka
kafka-stop:
    docker compose -f docker/kafka/docker-compose.yaml stop

# Remove local Kafka
kafka-down:
    docker compose -f docker/kafka/docker-compose.yaml down -v

# Upload Avro schemas to registry
kafka-avro-schema-upload:
    cargo nextest run --package schema_registry_mock --test upload_schemas --no-fail-fast --show-progress=none --color=always -- upload_schemas --exact --ignored

# Start all local infrastructure
infra-up: mocks-up postgres-up kafka-up

# Stop all local infrastructure
infra-stop: mocks-stop postgres-stop kafka-stop

# Remove all local infrastructure
infra-down: mocks-down postgres-down kafka-down

# Generate a local Kafka signing key outside the repo (key id is not in the key catalog)
signing-key-local app:
    mkdir -p -m 700 ~/.local/share/paw-kafka-signing/{{ app }}
    printf 'local-{{ app }}-ecdsa-v1' > ~/.local/share/paw-kafka-signing/{{ app }}/PAW_SIGNING_KEY_ID
    (umask 077 && openssl ecparam -name prime256v1 -genkey -noout | openssl pkcs8 -topk8 -nocrypt -outform DER | base64 -w0 > ~/.local/share/paw-kafka-signing/{{ app }}/PAW_SIGNING_PRIVATE_KEY_PKCS8_BASE64)

# Build the builder image locally (pre-compiled deps, used by docker-build-fast)
builder-image app features="":
    docker build \
        --build-arg BUILDER_APP={{ app }} \
        {{ if features == "" { "" } else { "--build-arg BUILDER_FEATURES=" + features } }} \
        -f docker/builder/Dockerfile \
        -t paw-rust-builder:local \
        .

# Build Docker image for an app  (e.g. just docker-build utgang)
docker-build app features="":
    docker build \
        --build-arg APP={{ app }} \
        {{ if features == "" { "" } else { "--build-arg FEATURES=" + features } }} \
        -t {{ app }}:local \
        .

# Build via the pre-compiled builder image, as CI does for the pilot app
docker-build-fast app features="": (builder-image app features)
    docker build \
        --build-arg APP={{ app }} \
        {{ if features == "" { "" } else { "--build-arg FEATURES=" + features } }} \
        -f docker/app/Dockerfile \
        -t {{ app }}:local \
        .

# Generate Leesah .avsc from .avdl (requires java; downloads avro-tools to target/).
# PersonhendelseHode.avsc is hand-written and not touched.
leesah-avsc version="1.12.0":
    #!/usr/bin/env bash
    set -euo pipefail
    jar="target/avro-tools-{{ version }}.jar"
    mkdir -p target
    [ -f "$jar" ] || curl -sSfL -o "$jar" "https://repo1.maven.org/maven2/org/apache/avro/avro-tools/{{ version }}/avro-tools-{{ version }}.jar"
    out=domain/pdl_hendelser/avro/avsc/leesah
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    java -jar "$jar" idl2schemata domain/pdl_hendelser/avro/avdl/leesah/Personhendelse.avdl "$tmp"
    rm -rf "$out/opplysninger" && mkdir -p "$out/opplysninger"
    mv "$tmp/Personhendelse.avsc" "$out/"
    mv "$tmp"/*.avsc "$out/opplysninger/"
