#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Build a Debian package for gpui-file-explorer without root privileges.
#
# The package layout follows the usual FHS locations:
#   /usr/bin/gpui-file-explorer
#   /usr/share/applications/gpui-file-explorer.desktop
#   /usr/share/icons/hicolor/<size>/apps/gpui-file-explorer.png
#   /usr/share/doc/gpui-file-explorer/{README.md,copyright,LICENSE,NOTICE.md,NOTICE-repo.md,NOTICE-app.md,app/NOTICE.md,app/LICENSE}
#   NOTICES: NOTICE.md / NOTICE-app.md / app/NOTICE.md = app/NOTICE.md（詳細版）、
#            NOTICE-repo.md = ルート NOTICE.md（要約版）。README の
#            [NOTICE.md](NOTICE.md) を詳細版へ解決するためこの配置にする。
#
# `dpkg-deb --root-owner-group` sets root ownership inside the archive, so the
# script must run as a normal user. Nothing is installed on the host.
#
# Runtime dependencies are derived from `ldd` + `dpkg -S`, with `libvulkan1`
# added explicitly because wgpu loads the Vulkan loader with dlopen.
#
# --skip-build reuses the existing release binary. To avoid shipping a stale
# binary that still reports the same version, the script additionally rejects a
# binary that is older than any of app/src, app/build.rs, app/Cargo.toml,
# core/src, core/Cargo.toml, the workspace-root Cargo.toml (profiles, features,
# resolver) or the workspace-root Cargo.lock (i.e. files newer than the binary
# are detected with `find -newer`). app/native-libs/ is
# deliberately excluded: scripts/dev-setup.sh regenerates that host-specific
# symlink tree, so re-running setup must not make a current binary look stale
# (BI13).
# --verify only compares an existing staging tree against the current sources
# (read-only); it never builds, copies or removes anything. It compares the
# staged DEBIAN/control with the control metadata inside the existing .deb, and
# checks usr/bin/<pkg>: executable, matching --version, not older than the
# freshness sources, and byte-identical to the .deb's payload binary. It also
# verifies that relative Markdown links inside the staged NOTICE files resolve
# to files present in the stage (this catches a missing doc/app/LICENSE), and
# that DEBIAN/postinst and DEBIAN/postrm exist, are 0755 and match the sources
# (BI14), and that every doc/.desktop/icon streamed from the .deb payload is
# byte-identical to the staged copy (BK17). The maintainer scripts live in the
# .deb control tarfile, so --verify also streams ./postinst and ./postrm from
# it, byte-compares them with the staged copies and checks their tar mode is
# 0755 (BK18).
# --dry-run only resolves paths and prints the plan; no directory is created,
# nothing is deleted, copied or built.
# SOURCE_DATE_EPOCH is exported for dpkg-deb so the .deb is byte-reproducible
# (caller value wins; otherwise the HEAD commit time is used).
# The workspace-profile output normally lands in the root target/; the explicit
# `--target-dir "${app_dir}/target"` on `cargo build` keeps the binary at the
# path consumed below (app/target/release/).
set -euo pipefail

usage() {
  cat <<'EOF'
使い方: packaging/linux/build-deb.sh [オプション]

オプション:
  -o, --output-dir DIR  出力先（既定: packaging/linux/build）
      --skip-build      release バイナリを再ビルドせず既存のものを使う
                        （app/src・build.rs・Cargo.toml・core/src・
                         core/Cargo.toml・ルート Cargo.toml／Cargo.lock
                         より古い場合は拒否し再ビルドを促す。
                         app/native-libs/ は dev-setup.sh のホスト生成物のため対象外）
      --verify          既存ステージのドキュメント/.desktop/アイコンと
                         DEBIAN/control を現行ソース／既存 .deb の
                         メタデータと非破壊で照合し、usr/bin/<pkg> の
                         実行可否・バージョン・鮮度・.deb との一致も検証
                         （ビルド・コピー・削除なし、出力先も作らない）。
                          ステージの .desktop の Exec / TryExec 先頭トークンが
                          <pkg> と一致することも検証（BM21）。
                          NOTICE 内の相対リンクがステージ内で解決するかも検証
                          （BI14: DEBIAN/postinst と postrm の存在・実行権限・
                          ソースとの一致も検証）。.deb ペイロードのドキュメント/.desktop/アイコンに加え、
                          ctrl-tarfile の ./postinst / ./postrm もステージとバイト照合し、
                          モード 0755 も検証（BK18）
      --dry-run         解決済みパスと実行計画のみ表示
                         （削除・コピー・ビルドせず、出力先も作らない）
  -h, --help            このヘルプを表示

root では実行できません（dpkg-deb --root-owner-group が所有権を設定します）。
EOF
}

die() {
  echo "error: $*" >&2
  exit 1
}

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
app_dir="${repo_root}/app"
pkg="gpui-file-explorer"
out_dir="${repo_root}/packaging/linux/build"
skip_build=0
verify=0
dry_run=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    -o | --output-dir)
      [ "$#" -ge 2 ] || die "$1 には引数が必要です"
      out_dir="$2"
      shift
      ;;
    --skip-build)
      skip_build=1
      ;;
    --verify)
      verify=1
      ;;
    --dry-run)
      dry_run=1
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      usage >&2
      die "不明なオプション: $1"
      ;;
  esac
  shift
done

[ "$(id -u)" -ne 0 ] || die "root では実行しないでください（通常ユーザーで実行してください）"
command -v dpkg-deb >/dev/null 2>&1 || die "dpkg-deb が見つかりません（Debian/Ubuntu 系が必要です）"
command -v dpkg >/dev/null 2>&1 || die "dpkg が見つかりません"

# AW22: dpkg-deb(1) honours SOURCE_DATE_EPOCH for the ar container timestamp
# and clamps tar member mtimes, so the .deb is byte-reproducible. Callers may
# pin an explicit value; otherwise derive a stable one from the HEAD commit.
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
  source_epoch="$(git -C "${repo_root}" log -1 --format=%ct 2>/dev/null || true)"
  SOURCE_DATE_EPOCH="${source_epoch:-0}"
fi
case "${SOURCE_DATE_EPOCH}" in
  ''|*[!0-9]*) die "SOURCE_DATE_EPOCH が不正です: ${SOURCE_DATE_EPOCH}" ;;
esac
export SOURCE_DATE_EPOCH

version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "${app_dir}/Cargo.toml" | head -n1)"
[ -n "${version}" ] || die "app/Cargo.toml からバージョンを取得できません"
arch="$(dpkg --print-architecture)"
deb_version="${version}-1"
stage="${out_dir}/${pkg}_${deb_version}_${arch}"
deb="${stage}.deb"
# `cargo build` は workspace 化で既定の target/ がルートへ移ったため、
# 下のビルドで --target-dir "${app_dir}/target" を明示してここへ出力する。
binary="${app_dir}/target/release/${pkg}"

# Guard: never delete anything outside the chosen output directory. Normalize
# to an absolute path first so relative inputs (`.`, `..`) cannot bypass the
# check, and reject root/home/repo-root/its parents outright: the staging path
# would otherwise pass the prefix check while `rm -rf` targets a broad
# location.
if [ -z "${out_dir}" ]; then
  die "出力ディレクトリが空です"
fi
# Read-only modes must not create the output directory (AV23). A missing
# directory in --verify is reported as a missing stage below, and --dry-run
# resolves the path lexically without touching the filesystem.
if [ "${verify}" -eq 1 ] && [ ! -d "${out_dir}" ]; then
  die "ステージがありません: ${out_dir}/${pkg}_${deb_version}_${arch}（--verify は既存ステージの照合のみ行います）"
fi
if [ "${verify}" -eq 0 ] && [ "${dry_run}" -eq 0 ]; then
  mkdir -p -- "${out_dir}"
fi
if [ -d "${out_dir}" ]; then
  out_dir_abs="$(cd -- "${out_dir}" 2>/dev/null && pwd -P)"
elif command -v realpath >/dev/null 2>&1; then
  out_dir_abs="$(realpath -m -- "${out_dir}")"
else
  out_dir_abs="${out_dir}"
fi
[ -n "${out_dir_abs}" ] || die "出力ディレクトリを解決できません: ${out_dir}"
repo_root_abs="$(cd -- "${repo_root}" && pwd -P)"
parent_of_repo="$(dirname -- "${repo_root_abs}")"
case "${out_dir_abs}" in
  "/" | "${repo_root_abs}" | "${parent_of_repo}" | "${HOME}" | "${HOME}/")
    die "安全でない出力ディレクトリ: ${out_dir}" ;;
esac
out_dir="${out_dir_abs}"
stage="${out_dir}/${pkg}_${deb_version}_${arch}"
deb="${stage}.deb"
case "${stage}" in
  "${out_dir}"/*) ;;
  *) die "安全でないステージングパス: ${stage}" ;;
esac

# Source → staged-path pairs shared by the build-time gate and --verify.
# The old gate only compared copies made in the same run, so a stale committed
# staging tree (.desktop / icons / NOTICE-app.md / ...) went unnoticed.
# .desktop and every hicolor icon are now covered too.
doc_pairs=(
  "${repo_root}/app/README.md|${stage}/usr/share/doc/${pkg}/README.md"
  "${repo_root}/packaging/linux/copyright|${stage}/usr/share/doc/${pkg}/copyright"
  "${repo_root}/LICENSE|${stage}/usr/share/doc/${pkg}/LICENSE"
  "${repo_root}/LICENSE|${stage}/usr/share/doc/${pkg}/app/LICENSE"
  # README の [NOTICE.md](NOTICE.md) を詳細版へ解決するため、doc/NOTICE.md には
  # app/NOTICE.md を入れる。リポジトリ版の要約は NOTICE-repo.md として同梱する。
  "${repo_root}/app/NOTICE.md|${stage}/usr/share/doc/${pkg}/NOTICE.md"
  "${repo_root}/NOTICE.md|${stage}/usr/share/doc/${pkg}/NOTICE-repo.md"
  "${repo_root}/app/NOTICE.md|${stage}/usr/share/doc/${pkg}/NOTICE-app.md"
  "${repo_root}/app/NOTICE.md|${stage}/usr/share/doc/${pkg}/app/NOTICE.md"
  "${repo_root}/packaging/linux/${pkg}.desktop|${stage}/usr/share/applications/${pkg}.desktop"
)
shopt -s nullglob
for icon in "${repo_root}/packaging/linux/icons/hicolor"/*/apps/*; do
  rel="${icon#"${repo_root}/packaging/linux/icons/"}"
  doc_pairs+=("${icon}|${stage}/usr/share/icons/${rel}")
done
shopt -u nullglob

# BI14: maintainer scripts refresh the desktop database for the shipped
# .desktop entry (MimeType=inode/directory;). They are part of the package
# layout and are checked both at build time and by read-only --verify.
maintainer_scripts=(postinst postrm)

# Files whose mtime must not exceed the packaged binary. Shared by the
# --skip-build freshness gate and the read-only --verify binary check, so the
# two cannot drift apart (AX15). Only existing paths are passed to `find`.
# app/native-libs/ is intentionally absent (host-generated by dev-setup.sh,
# BI13). The workspace-root Cargo.toml is included as well: profile, feature
# and resolver settings there change the release binary without touching any
# member manifest, so it must be covered by both --skip-build and --verify
# (BJ02).
freshness_paths=()
for path in \
  "${app_dir}/src" \
  "${app_dir}/build.rs" \
  "${app_dir}/Cargo.toml" \
  "${repo_root}/Cargo.toml" \
  "${repo_root}/Cargo.lock" \
  "${repo_root}/core/src" \
  "${repo_root}/core/Cargo.toml"; do
  if [ -e "${path}" ]; then
    freshness_paths+=("${path}")
  fi
done

verify_staged_docs() {
  [ -d "${stage}" ] ||
    die "ステージがありません: ${stage}（--verify は既存ステージの照合のみ行います）"
  local pair src installed mismatches=0
  for pair in "${doc_pairs[@]}"; do
    src="${pair%%|*}"
    installed="${pair#*|}"
    if [ ! -f "${installed}" ]; then
      echo "照合 NG (欠落): ${installed}" >&2
      mismatches=$((mismatches + 1))
    elif ! cmp -s -- "${src}" "${installed}"; then
      echo "照合 NG (不一致): ${installed} (source: ${src})" >&2
      mismatches=$((mismatches + 1))
    else
      echo "照合 OK: ${installed}"
    fi
  done
  if [ "${mismatches}" -ne 0 ]; then
    die "${mismatches} 件の不一致があります（ビルド・コピー・削除は行っていません）"
  fi
  echo "すべてのステージング済みファイルが現行ソースと一致しました: ${stage}"
}

# BI14: --verify must confirm the desktop-database maintainer scripts exist in
# the stage, are executable (0755) and match the repository sources byte for
# byte. Without them the shipped .desktop entry never registers its MimeType.
verify_maintainer_scripts() {
  local name src installed src_mode installed_mode
  command -v stat >/dev/null 2>&1 || die "stat が見つかりません（maintainer script のモード検証に必要です）"
  for name in "${maintainer_scripts[@]}"; do
    src="${repo_root}/packaging/linux/DEBIAN/${name}"
    installed="${stage}/DEBIAN/${name}"
    [ -x "${src}" ] || die "maintainer script が実行可能ではありません: ${src}"
    # BJ14: executable bit alone is not enough; dpkg requires 0755 and a
    # stray 0700/0777 copy would still pass `[ -x ]`.
    src_mode="$(stat -c '%a' -- "${src}")"
    [ "${src_mode}" = 755 ] ||
      die "maintainer script のモードが 0755 ではありません: ${src} (${src_mode})"
    [ -f "${installed}" ] || die "ステージに maintainer script がありません: ${installed}"
    [ -x "${installed}" ] || die "maintainer script が実行可能ではありません: ${installed}"
    installed_mode="$(stat -c '%a' -- "${installed}")"
    [ "${installed_mode}" = 755 ] ||
      die "maintainer script のモードが 0755 ではありません: ${installed} (${installed_mode})"
    cmp -s -- "${src}" "${installed}" ||
      die "maintainer script が現行ソースと一致しません: ${installed} (source: ${src})"
    echo "照合 OK: ${installed} (0755, source と一致)"
  done
}

# BA02: a relative Markdown link in a staged NOTICE file must resolve inside
# the stage. The old layout installed app/NOTICE.md at doc/app/NOTICE.md but
# omitted doc/app/LICENSE, so its [LICENSE](LICENSE) link was dangling.
# Only NOTICE files are checked: app/README.md intentionally links to
# repository-only files (DESIGN.md, notes/, screenshot/) that are not shipped.
verify_notice_links() {
  local doc_dir="${stage}/usr/share/doc/${pkg}"
  local notice_files=(
    "${doc_dir}/NOTICE.md"
    "${doc_dir}/NOTICE-repo.md"
    "${doc_dir}/NOTICE-app.md"
    "${doc_dir}/app/NOTICE.md"
  )
  command -v realpath >/dev/null 2>&1 || die "realpath が見つかりません（NOTICE リンク検証に必要です）"
  local notice target resolved mismatch=0
  for notice in "${notice_files[@]}"; do
    [ -f "${notice}" ] || {
      echo "照合 NG (欠落): ${notice}" >&2
      mismatch=$((mismatch + 1))
      continue
    }
    while IFS= read -r target; do
      [ -n "${target}" ] || continue
      case "${target}" in
        \#*|*://*|mailto:*) continue ;;  # ページ内アンカー・外部 URL は対象外
      esac
      target="${target%%#*}"  # フラグメントを除く
      target="${target%% *}"  # リンクタイトルを除く
      [ -n "${target}" ] || continue
      resolved="$(cd -- "$(dirname -- "${notice}")" && realpath -m -- "${target}")" ||
        { echo "照合 NG (解決不能): ${notice} -> ${target}" >&2; mismatch=$((mismatch + 1)); continue; }
      case "${resolved}" in
        "${doc_dir}"/*) ;;
        *)
          echo "照合 NG (doc 外へのリンク): ${notice} -> ${target} (${resolved})" >&2
          mismatch=$((mismatch + 1))
          continue
          ;;
      esac
      if [ ! -e "${resolved}" ]; then
        echo "照合 NG (リンク先欠落): ${notice} -> ${target} (${resolved})" >&2
        mismatch=$((mismatch + 1))
      else
        echo "照合 OK (相対リンク): ${notice} -> ${target}"
      fi
    done < <(grep -oE '\]\([^)]+\)' "${notice}" | sed -E 's/^\]\(//; s/\)$//')
  done
  if [ "${mismatch}" -ne 0 ]; then
    die "${mismatch} 件の切れた NOTICE 相対リンクがあります"
  fi
  echo "すべての NOTICE 相対リンクがステージ内で解決しました: ${doc_dir}"
}

# Also compare the staged control file with the metadata embedded in the
# existing .deb, so a committed package built from an older control goes
# unnoticed by the byte-for-byte source/stage check alone.
verify_control() {
  [ -f "${stage}/DEBIAN/control" ] ||
    die "ステージの DEBIAN/control がありません: ${stage}/DEBIAN/control"
  grep -qx "Package: ${pkg}" "${stage}/DEBIAN/control" ||
    die "control の Package が不正です: ${stage}/DEBIAN/control"
  grep -qx "Version: ${deb_version}" "${stage}/DEBIAN/control" ||
    die "control の Version が不正です: ${stage}/DEBIAN/control"
  grep -qx "Architecture: ${arch}" "${stage}/DEBIAN/control" ||
    die "control の Architecture が不正です: ${stage}/DEBIAN/control"
  [ -f "${deb}" ] ||
    die "既存 .deb がありません: ${deb}（--verify は既存 .deb との照合も行います）"
  # AW23: check the values embedded in the .deb itself as well as the staged
  # copy, so a stale/mismatched package is caught even if both controls agree.
  deb_control="$(dpkg-deb --ctrl-tarfile "${deb}" | tar -xO ./control 2>/dev/null)" ||
    die "既存 .deb から control を読み取れません: ${deb}"
  grep -qx "Package: ${pkg}" <<<"${deb_control}" ||
    die ".deb の control の Package が不正です: ${deb}"
  grep -qx "Version: ${deb_version}" <<<"${deb_control}" ||
    die ".deb の control の Version が不正です: ${deb}"
  if cmp -s -- "${stage}/DEBIAN/control" \
      <(dpkg-deb --ctrl-tarfile "${deb}" | tar -xO ./control 2>/dev/null); then
    echo "照合 OK: ${stage}/DEBIAN/control == ${deb} の control"
  else
    echo "照合 NG (不一致): ${stage}/DEBIAN/control vs ${deb} の control" >&2
    die "DEBIAN/control と既存 .deb のメタデータが一致しません"
  fi
}

# BM21: a byte-identical .desktop is not enough if its Exec/TryExec still
# point at a renamed binary. The first token of each entry (the program before
# any %f field code) must be exactly ${pkg}, otherwise the shipped launcher
# cannot start the installed binary. Read-only, like the other --verify gates.
verify_desktop_exec() {
  local desktop="${stage}/usr/share/applications/${pkg}.desktop"
  local line program exec_count=0 try_count=0
  [ -f "${desktop}" ] || die "ステージに .desktop がありません: ${desktop}"
  # BP05: the old `grep -E '^Exec='` only inspected the first match, so a
  # duplicate or a later bad entry slipped through. Scan every Exec / TryExec
  # line and reject duplicate keys, mirroring scripts/check.sh (BO12).
  while IFS= read -r line || [ -n "${line}" ]; do
    case "${line}" in
      Exec=*)
        exec_count=$((exec_count + 1))
        program="${line#Exec=}"
        program="${program%%[[:space:]]*}"
        if [ "${program}" != "${pkg}" ]; then
          die ".desktop の Exec 先頭トークンが ${pkg} ではありません: ${program}"
        fi
        ;;
      TryExec=*)
        try_count=$((try_count + 1))
        program="${line#TryExec=}"
        program="${program%%[[:space:]]*}"
        if [ "${program}" != "${pkg}" ]; then
          die ".desktop の TryExec 先頭トークンが ${pkg} ではありません: ${program}"
        fi
        ;;
    esac
  done < "${desktop}"
  if [ "${exec_count}" -eq 0 ] || [ "${try_count}" -eq 0 ]; then
    die ".desktop に Exec / TryExec がありません: ${desktop}"
  fi
  if [ "${exec_count}" -gt 1 ] || [ "${try_count}" -gt 1 ]; then
    die ".desktop に Exec / TryExec の重複があります: Exec=${exec_count} TryExec=${try_count}"
  fi
  echo "照合 OK: ${desktop} の Exec / TryExec == ${pkg} (重複なし)"
}

# AX15: --verify must also check the packaged binary itself, not only docs and
# control metadata. Everything here is read-only: the staged file is executed
# with --version, its mtime is compared with the shared source freshness list,
# and its bytes are compared with the binary inside the existing .deb through
# process substitution (no temp file, no extraction to disk).
verify_staged_binary() {
  local staged_binary="${stage}/usr/bin/${pkg}"
  local staged_version stale_source
  [ -f "${staged_binary}" ] ||
    die "ステージにバイナリがありません: ${staged_binary}"
  [ -x "${staged_binary}" ] ||
    die "ステージのバイナリが実行可能ではありません: ${staged_binary}"
  if ! staged_version="$("${staged_binary}" --version 2>/dev/null)"; then
    die "ステージのバイナリの --version が失敗しました: ${staged_binary}"
  fi
  case "${staged_version}" in
    "${pkg} ${version}") ;;
    *)
      die "ステージのバイナリのバージョン不一致: ${staged_version}（expected: ${pkg} ${version}）"
      ;;
  esac
  stale_source="$(find "${freshness_paths[@]}" \
    -newer "${staged_binary}" -print -quit || true)"
  if [ -n "${stale_source}" ]; then
    die "ステージのバイナリがソースより古いです: ${stale_source}（再ビルドしてください）"
  fi
  if cmp -s -- "${staged_binary}" \
      <(dpkg-deb --fsys-tarfile "${deb}" | tar -xO "./usr/bin/${pkg}" 2>/dev/null); then
    echo "照合 OK: ${staged_binary} (${staged_version}) == ${deb} の usr/bin/${pkg}"
  else
    die "ステージのバイナリと ${deb} の usr/bin/${pkg} が一致しません"
  fi
}

# BK17: the binary check above is not enough -- a .deb can still ship stale
# docs, a stale .desktop or stale icons even when its usr/bin binary matches.
# Stream every doc_pairs member straight out of the existing .deb with
# `dpkg-deb --fsys-tarfile | tar -xO` and compare it with the staged copy; no
# extraction to disk and no temp file, so --verify stays read-only.
# BK18: maintainer scripts are NOT in the filesystem tarfile: they live in the
# control tarfile as ./postinst and ./postrm. Stream those too, compare bytes
# with the staged copies and check the tar member mode is 0755 (a byte-matching
# but non-executable script would leave the .desktop MimeType unregistered).
verify_deb_payload_files() {
  [ -f "${deb}" ] || die "既存 .deb がありません: ${deb}"
  local pair installed deb_member mismatches=0
  local name deb_ctrl_listing member_mode
  for pair in "${doc_pairs[@]}"; do
    installed="${pair#*|}"
    deb_member=".${installed#"${stage}"}"
    if cmp -s -- "${installed}" \
        <(dpkg-deb --fsys-tarfile "${deb}" | tar -xO "${deb_member}" 2>/dev/null); then
      echo "照合 OK: ${deb} の ${deb_member} == ${installed}"
    else
      echo "照合 NG: ${deb} の ${deb_member} != ${installed}" >&2
      mismatches=$((mismatches + 1))
    fi
  done

  # The tar listing is needed for the mode check; read it once for both scripts.
  deb_ctrl_listing="$(dpkg-deb --ctrl-tarfile "${deb}" | tar -tvf - 2>/dev/null)" ||
    die "既存 .deb から control tarfile の一覧を読み取れません: ${deb}"
  for name in "${maintainer_scripts[@]}"; do
    installed="${stage}/DEBIAN/${name}"
    deb_member="./${name}"
    if cmp -s -- "${installed}" \
        <(dpkg-deb --ctrl-tarfile "${deb}" | tar -xO "${deb_member}" 2>/dev/null); then
      echo "照合 OK: ${deb} の control tarfile ${deb_member} == ${installed}"
    else
      echo "照合 NG: ${deb} の control tarfile ${deb_member} != ${installed}" >&2
      mismatches=$((mismatches + 1))
    fi
    # GNU tar prints symbolic mode in the first column (e.g. -rwxr-xr-x = 0755).
    member_mode="$(awk -v member="${deb_member}" \
      '$NF == member { print $1; exit }' <<<"${deb_ctrl_listing}")"
    case "${member_mode}" in
      -rwxr-xr-x) ;;
      *)
        echo "照合 NG (モード): ${deb} の ${deb_member} が 0755 ではありません (${member_mode:-<欠落>})" >&2
        mismatches=$((mismatches + 1))
        ;;
    esac
  done

  if [ "${mismatches}" -ne 0 ]; then
    die "${mismatches} 件の .deb ペイロード（doc/.desktop/アイコン/postinst/postrm）不一致があります"
  fi
  echo "すべての .deb ペイロードがステージと一致しました: ${deb}"
}

# Dry-run: print the resolved paths and the exact plan, but never create a
# directory, delete a file, copy anything or invoke cargo/dpkg-deb.
if [ "${dry_run}" -eq 1 ]; then
  echo "ドライラン: 削除・コピー・ビルドは行いません"
  echo "  repo root : ${repo_root}"
  echo "  output dir: ${out_dir}"
  echo "  stage     : ${stage}"
  echo "  deb       : ${deb}"
  echo "  binary    : ${binary}"
  echo "  version   : ${deb_version} (arch: ${arch})"
  echo "実行予定:"
  echo "  1. ステージを削除: ${stage}"
  echo "  2. 既存 DEB を削除: ${deb}"
  if [ "${skip_build}" -eq 1 ]; then
    echo "  3. release ビルドはスキップし、既存バイナリのバージョン/鮮度を検証"
  else
    echo "  3. cargo build --release --locked → ${binary}"
  fi
  echo "  4. バイナリ/.desktop/アイコン/ドキュメント/DEBIAN メンテナンススクリプトを ${stage} へ配置"
  echo "  5. ステージング済みファイルと現行ソースを照合"
  echo "  6. DEBIAN/control を生成して ${deb} をビルド"
  echo "  7. ビルド後、手動で --verify を実行してステージと .deb を照合"
  printf '  照合対象 (%d 件):\n' "${#doc_pairs[@]}"
  for pair in "${doc_pairs[@]}"; do
    echo "    ${pair%%|*} -> ${pair#*|}"
  done
  exit 0
fi

# Read-only mode: check an existing staging tree and stop before any destructive
# step (stage removal, .deb removal, cargo build, dpkg-deb).
if [ "${verify}" -eq 1 ]; then
  verify_staged_docs
  verify_maintainer_scripts
  verify_notice_links
  verify_control
  verify_desktop_exec
  verify_staged_binary
  verify_deb_payload_files
  exit 0
fi

rm -rf -- "${stage}"
# AU07: a failed build must not leave a previous .deb at the documented path.
# ${deb} is ${stage}.deb inside the already-validated output directory.
case "${deb}" in
  "${out_dir}"/*.deb) rm -f -- "${deb}" ;;
  *) die "安全でない出力先: ${deb}" ;;
esac
mkdir -p "${stage}/DEBIAN" "${stage}/usr/bin" "${stage}/usr/share/applications"

if [ "${skip_build}" -eq 0 ]; then
  echo "release ビルド中…"
  cargo build --release --locked --manifest-path "${app_dir}/Cargo.toml" \
    --target-dir "${app_dir}/target"
fi
[ -x "${binary}" ] || die "release バイナリがありません: ${binary}（--skip-build を外して再実行してください）"

# Verify the existing binary actually matches this source version before it is
# packaged. Without this, --skip-build can silently ship a stale binary.
if ! binary_version="$("${binary}" --version 2>/dev/null)"; then
  die "release バイナリの --version が失敗しました: ${binary}"
fi
case "${binary_version}" in
  "${pkg} ${version}") ;;
  *) die "release バイナリのバージョン不一致: ${binary_version}（expected: ${pkg} ${version}）" ;;
esac

# With --skip-build the binary is not rebuilt, so the version check above alone
# cannot catch a stale binary from an earlier build of the same version. Detect
# any source/build/Cargo file newer than the binary and refuse to
# package it. core/src and core/Cargo.toml must be included: since the core
# extraction they are linked into the binary just as much as app/src is.
if [ "${skip_build}" -eq 1 ]; then
  # workspace 化前の残骸は app/Cargo.lock と poc/Cargo.lock の 2 つがあり、
  # いずれも未使用（正本はルート Cargo.lock）。指示により削除はしないが、
  # 個別ビルド等で更新されていたら警告する。
  for leftover_lock in "${app_dir}/Cargo.lock" "${repo_root}/poc/Cargo.lock"; do
    if [ -f "${leftover_lock}" ] && [ "${leftover_lock}" -nt "${repo_root}/Cargo.lock" ]; then
      echo "警告: ${leftover_lock} は workspace では未使用です（正本: ${repo_root}/Cargo.lock）。" >&2
    fi
  done
  # AU06: core/src and core/Cargo.toml are part of the linked binary as well;
  # the shared `freshness_paths` above includes them so a core-only change
  # cannot ship with an old binary under --skip-build.
  [ "${#freshness_paths[@]}" -gt 0 ] || die "鮮度チェック対象が見つかりません"
  # `-print -quit` stops at the first match; `|| true` keeps `set -e` from
  # aborting on a transient find error before our own error message is shown.
  stale_source="$(find "${freshness_paths[@]}" \
    -newer "${binary}" -print -quit || true)"
  if [ -n "${stale_source}" ]; then
    die "release バイナリがソースより古いです: ${stale_source}（--skip-build を外して再ビルドしてください）"
  fi
fi

echo "パッケージを構成中…"
install -Dm755 "${binary}" "${stage}/usr/bin/${pkg}"
install -Dm644 "${repo_root}/packaging/linux/${pkg}.desktop" \
  "${stage}/usr/share/applications/${pkg}.desktop"

shopt -s nullglob
for icon in "${repo_root}/packaging/linux/icons/hicolor"/*/apps/*; do
  rel="${icon#"${repo_root}/packaging/linux/icons/"}"
  install -Dm644 "${icon}" "${stage}/usr/share/icons/${rel}"
done
shopt -u nullglob

doc_dir="${stage}/usr/share/doc/${pkg}"
install -Dm644 "${repo_root}/app/README.md" "${doc_dir}/README.md"
install -Dm644 "${repo_root}/packaging/linux/copyright" "${doc_dir}/copyright"
install -Dm644 "${repo_root}/LICENSE" "${doc_dir}/LICENSE"
# BA09: the bundled README's `[NOTICE.md](NOTICE.md)` must reach the detailed
# third-party inventory. Keep the source link valid in the repository (where
# app/README.md sits next to app/NOTICE.md) by installing the detailed notice
# as doc/NOTICE.md; the repository summary is shipped as NOTICE-repo.md.
install -Dm644 "${repo_root}/app/NOTICE.md" "${doc_dir}/NOTICE.md"
install -Dm644 "${repo_root}/NOTICE.md" "${doc_dir}/NOTICE-repo.md"
install -Dm644 "${repo_root}/app/NOTICE.md" "${doc_dir}/NOTICE-app.md"
# NOTICE-repo.md links to `app/NOTICE.md`, and that copy links to `LICENSE`.
# Install both at those relative paths so every NOTICE link resolves in the
# package (BA02). Repository-side links are left unchanged.
install -Dm644 "${repo_root}/app/NOTICE.md" "${doc_dir}/app/NOTICE.md"
install -Dm644 "${repo_root}/LICENSE" "${doc_dir}/app/LICENSE"

# Gate: every staged file in doc_pairs (docs, .desktop and hicolor icons) must
# match the current repository source byte-for-byte. Earlier packages under
# packaging/linux/build/ shipped a NOTICE-app.md without the tracing /
# tracing-subscriber entries and no LICENSE. Here the files were just copied
# from those sources, so a mismatch means the packaging layout regressed.
# To check an already-existing staging tree use `--verify`, which never builds,
# copies or deletes. Abort before dpkg-deb; a stale .deb was already removed at
# the start of this run, so a failure here leaves no package at the README path.
for pair in "${doc_pairs[@]}"; do
  src="${pair%%|*}"
  installed="${pair#*|}"
  cmp -s -- "${src}" "${installed}" ||
    die "doc が現行ソースと一致しません: ${installed} (source: ${src})"
done
verify_notice_links

# BI14: install the desktop-database maintainer scripts (0755) and gate them
# against the sources just like the docs before the package is built.
for script in "${maintainer_scripts[@]}"; do
  install -Dm755 "${repo_root}/packaging/linux/DEBIAN/${script}" \
    "${stage}/DEBIAN/${script}"
done
verify_maintainer_scripts
# BP05: run the same Exec / TryExec gate on the freshly staged .desktop in the
# build path (it used to run only under --verify), so a bad launcher is caught
# before dpkg-deb packages it.
verify_desktop_exec

# Runtime dependencies from the ELF headers plus the dlopen'ed Vulkan loader.
compute_depends() {
  local elf="$1" lib pkg_name
  local -a found=()
  while IFS= read -r lib; do
    [ -n "${lib}" ] || continue
    # Only absolute paths from the dynamic loader are plausible library names.
    # Reject relative paths, symlinks with spaces already split, and anything
    # outside the usual library directories before asking dpkg about it.
    case "${lib}" in
      /lib/*|/usr/lib/*|/lib64/*|/usr/lib64/*) ;;
      *) continue ;;
    esac
    [ -e "${lib}" ] || continue
    # `dpkg -S` can print localized diversion lines first (e.g. for
    # ld-linux); only accept lines that start with a package name.
    pkg_name="$(dpkg -S "${lib}" 2>/dev/null \
      | grep -E '^[a-z0-9][a-z0-9+.-]*(:[a-z0-9-]+)?: ' \
      | head -n1 | cut -d: -f1 || true)"
    case "${pkg_name}" in
      ''|*[!a-z0-9+.-]*) continue ;;
    esac
    found+=("${pkg_name}")
  done < <(ldd "${elf}" 2>/dev/null | awk '/=> \// {print $3} /^\t\/.*\.so/ {print $1}')
  found+=("libvulkan1")
  printf '%s\n' "${found[@]}" | sort -u | paste -sd, - | sed 's/,/, /g'
}

depends="$(compute_depends "${binary}")"
[ -n "${depends}" ] || die "依存パッケージを決定できませんでした"
installed_size="$(du -sk "${stage}" | cut -f1)"

# BJ15: DEBIAN/postinst and postrm call update-desktop-database (provided by
# desktop-file-utils) for the shipped MimeType=inode/directory; recommend it so
# the refresh actually runs on typical installs. The scripts stay guarded, so
# absence of the package only degrades the launcher registration.
cat >"${stage}/DEBIAN/control" <<EOF
Package: ${pkg}
Version: ${deb_version}
Section: utils
Priority: optional
Architecture: ${arch}
Maintainer: Seduce0068 <32996406+Seduce0068@users.noreply.github.com>
Installed-Size: ${installed_size}
Depends: ${depends}
Recommends: libfontconfig1, desktop-file-utils
Homepage: https://github.com/Seduce0068/gpui-file-explorer
Description: GPUI-based cross-platform file explorer
 A fast file explorer prototype built with GPUI (Zed's UI framework)
 using gpui-kit. Linux/Wayland-first, with asynchronous directory loading,
 file watching, safe cut/copy/paste and inline rename.
EOF

echo "DEB を作成中…"
dpkg-deb --root-owner-group --build "${stage}" "${deb}" >/dev/null

echo
echo "作成しました: ${deb}"
dpkg-deb --info "${deb}"
echo
echo "内容（先頭 20 行）:"
# AU14: under `set -o pipefail`, `head` may close the pipe early and make this
# pipeline fail with SIGPIPE even though dpkg-deb succeeded.
dpkg-deb --contents "${deb}" | sed -n '1,20p'
echo
echo "展開して --version を確認する例:"
echo "  dpkg-deb -x '${deb}' /tmp/gpui-fe-deb && /tmp/gpui-fe-deb/usr/bin/${pkg} --version"
