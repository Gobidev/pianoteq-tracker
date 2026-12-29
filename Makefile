# Build targets for the Rust rewrite. Run `make` from the repo root.

CARGO      ?= cargo
WASM_TARGET := wasm32-unknown-unknown
WASM_DIR   := crates/tracker-cli/wasm
ARCHIVE    ?= $(HOME)/.local/share/Modartt/Pianoteq/Archive
OUT        ?= index.html

# CARGO_TARGET_DIR defaults to ./target unless set in the environment.
TARGET_DIR := $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR),target)

.PHONY: all wasm index clean test-cdp aur-srcinfo

all: index

test-cdp: index
	scripts/cdp/run.sh

# dashboard-wasm depends on tracker-core, so edits in either crate must
# trigger a fresh wasm build (and thus fresh glue via wasm-bindgen).
DASHBOARD_SRCS := $(shell find crates/dashboard-wasm crates/tracker-core -name '*.rs')

wasm: $(WASM_DIR)/dashboard_wasm.js $(WASM_DIR)/dashboard_wasm_bg.wasm

$(TARGET_DIR)/$(WASM_TARGET)/release/dashboard_wasm.wasm: $(DASHBOARD_SRCS)
	$(CARGO) build --release --target $(WASM_TARGET) -p dashboard-wasm

$(WASM_DIR)/dashboard_wasm.js $(WASM_DIR)/dashboard_wasm_bg.wasm: $(TARGET_DIR)/$(WASM_TARGET)/release/dashboard_wasm.wasm
	wasm-bindgen --target web --no-typescript \
		--out-dir $(WASM_DIR) \
		$(TARGET_DIR)/$(WASM_TARGET)/release/dashboard_wasm.wasm

index: wasm
	$(CARGO) run --release -p tracker-cli -- -i "$(ARCHIVE)" -o "$(OUT)"

clean:
	rm -rf $(WASM_DIR)

aur-srcinfo:
	cd packaging/aur && makepkg --printsrcinfo > .SRCINFO
