#!/usr/bin/env bash
# Builds steady.hlsl for the native pass root (steady.pc.dxil) and for the heap roots of 1,000,000 and
# 2,097,152 views (steady.1m.dxil, steady.2m.dxil). DXC names the compiler; DXV its validator, else the dxil.dll
# beside the compiler validates while it compiles.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dxc="${DXC:-dxc}"
dxv="${DXV:-}"
export LD_LIBRARY_PATH="${DXC_LIB:-$(dirname "$dxc")/../lib}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
cd "$here"
stage="$(mktemp -d ./.steady.XXXXXX)"
trap 'rm -rf "$stage"' EXIT
build() {
    local name="$1"
    shift
    "$dxc" -nologo -T cs_6_6 -E main -HV 2021 -O3 -Qstrip_reflect -Qstrip_debug -WX "$@" -Fo "$stage/$name" steady.hlsl
    if [[ -n "$dxv" ]]; then
        verdict="$("$dxv" "$stage/$name" 2>&1)"
        [[ "$verdict" == *"Validation succeeded"* ]] || { echo "$name: $verdict" >&2; exit 1; }
    fi
}
build steady.pc.dxil -DSTEADY_PC_ROOT
build steady.1m.dxil
build steady.2m.dxil -DLARP_VIEW_HEAP_SIZE=2097152u
cp "$stage"/steady.*.dxil .
sha256sum --text steady.*.dxil steady*.hlsl steady*.hlsli > SHA256SUMS
cat SHA256SUMS
