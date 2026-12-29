#!/usr/bin/env bash
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

set -euo pipefail

coverage_dir=${CARGO_LLVM_COV_TARGET_DIR:?Set the absolute coverage target directory}
llvm_tools="$(rustc --print target-libdir)/../bin"
llvm_cov=${LLVM_COV:-$llvm_tools/llvm-cov}
llvm_profdata=${LLVM_PROFDATA:-$llvm_tools/llvm-profdata}

write_build_manifest() {
  {
    git rev-parse HEAD
    printf '%s\n' "${GITHUB_RUN_ID:?}"
    rustc -vV
    cargo --version
    cargo llvm-cov --version
    "$llvm_cov" --version
    "$llvm_profdata" --version
  } > "$1/build.txt"

  # Include the test harnesses, runtime binaries and dynamic libraries. Read
  # the exact files the report will use and compare paths as well as bytes.
  (
    cd "$coverage_dir"
    find debug -maxdepth 2 -type f \( -perm -0100 -o -name '*.so' \) -print0 \
      | LC_ALL=C sort -z | xargs -0 -r sha256sum
  ) > "$1/binaries.sha256"
  test -s "$1/binaries.sha256"
}

run_shard() {
  local shard=$1 artifact=$2
  case "$shard" in
    coverage-bluets|coverage-rest) ;;
    *) echo "::error::Unknown coverage shard: $shard"; exit 1 ;;
  esac

  mkdir -p "$artifact"
  cargo llvm-cov clean
  export BLUEICE_COVERAGE_TEST_INVENTORY="$artifact/harnesses.tsv"
  : > "$BLUEICE_COVERAGE_TEST_INVENTORY"
  export BLUEICE_GE5_CLI_BINARY="$coverage_dir/debug/bluetsc"
  export LLVM_PROFILE_FILE_NAME="blueice-$shard-%4m.profraw"
  # The test invocation must still compile every workspace target so that
  # package features and subprocess binaries match the unsharded build.
  local runner host
  host=$(rustc --print host-tuple)
  runner=$(node -p 'JSON.stringify([process.execPath, process.argv[1], process.argv[2]])' \
    "$GITHUB_WORKSPACE/.github/scripts/run-workspace-test-shard.cjs" "$shard")
  # Cargo's environment runner is whitespace-delimited. Use the config
  # array to preserve paths with spaces.
  (
    eval "$(cargo llvm-cov show-env --sh)"
    export LLVM_PROFILE_FILE="$coverage_dir/$LLVM_PROFILE_FILE_NAME"
    cargo test --workspace --locked --tests --target-dir "$coverage_dir" \
      --config "target.$host.runner=$runner" -- --test-threads=2
  )

  LC_ALL=C sort -o "$artifact/harnesses.tsv" "$artifact/harnesses.tsv"
  cut -f3 "$artifact/harnesses.tsv" | awk -v shard="$shard" '$0 == shard { found=1 } END { exit !found }'
  write_build_manifest "$artifact"
  # Some tests deliberately terminate a child before it finishes writing.
  # Index the readable data here so only one profile needs to be uploaded.
  "$llvm_profdata" merge --sparse --failure-mode=all --num-threads=2 \
    -o "$artifact/profile.profdata" "$coverage_dir"/blueice-"$shard"-*.profraw
  (
    cd "$artifact"
    sha256sum profile.profdata > profile.sha256
  )
}

report_workspace() {
  local artifacts=$1 reference="$RUNNER_TEMP/coverage-report-build"
  local bluets="$artifacts/coverage-bluets" rest="$artifacts/coverage-rest"
  # Check the downloaded artifacts before spending time on the report build.
  local manifest
  for manifest in build.txt binaries.sha256 harnesses.tsv; do
    cmp "$bluets/$manifest" "$rest/$manifest"
  done
  local shard
  for shard in coverage-bluets coverage-rest; do
    local artifact="$artifacts/$shard"
    cut -f3 "$artifact/harnesses.tsv" | awk -v shard="$shard" '$0 == shard { found=1 } END { exit !found }'
    (
      cd "$artifact"
      sha256sum profile.profdata | cmp - profile.sha256
    )
  done

  mkdir -p "$reference"
  cargo llvm-cov clean
  (
    # show-env rewrites the target directory variable, so keep the original
    # path to match the paths embedded by Cargo into the shard binaries.
    eval "$(cargo llvm-cov show-env --sh)"
    export LLVM_PROFILE_FILE="$reference/build-%m.profraw"
    cargo test --workspace --locked --tests --target-dir "$coverage_dir" --no-run
  )
  write_build_manifest "$reference"
  cmp "$reference/build.txt" "$bluets/build.txt"
  cmp "$reference/binaries.sha256" "$bluets/binaries.sha256"
  # cargo-llvm-cov 0.9.4 uses the existing workspace-named indexed profile
  # when the target directory has no raw profiles.
  if [[ -n "$(find "$coverage_dir" -maxdepth 1 -name '*.profraw' -print -quit)" ]]; then
    echo '::error::Unexpected raw profiles in the clean coverage report build'
    exit 1
  fi
  local workspace_manifest workspace_root
  workspace_manifest=$(cargo locate-project --workspace --message-format plain)
  workspace_root=${workspace_manifest%/*}
  "$llvm_profdata" merge --sparse --failure-mode=any --num-threads=2 \
    -o "$coverage_dir/${workspace_root##*/}.profdata" \
    "$bluets/profile.profdata" "$rest/profile.profdata"

  # See development/browser_core/testing/TEST_PLAN.md. These process entry
  # points wire OS, GUI, or IPC functions whose pure logic is tested in the
  # library. The headless blueice-core binary remains covered by real
  # subprocess tests.
  cargo llvm-cov --workspace --locked --no-run \
    --ignore-filename-regex 'extension/src/main\.rs$|frontend-reference/src/main\.rs$|mcp-server/src/main\.rs$|mcp-server/src/server\.rs$|ai-assistant/src/bin/blueice-ai-assistant\.rs$' \
    --fail-under-lines 90 --summary-only | tee coverage-summary.txt
}

case "${1:-}" in
  run) run_shard "$2" "$3" ;;
  report) report_workspace "$2" ;;
  *) echo 'Usage: workspace-coverage.sh run SHARD ARTIFACT_DIR | report ARTIFACTS_DIR'; exit 1 ;;
esac
