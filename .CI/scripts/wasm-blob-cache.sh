#!/usr/bin/env bash
# OMC_WASM_BLOB_CACHE of the openmodelica_wasm_jit build script:
#   wasm-blob-cache.sh get|put KEY FILE
# keeps FILE as wasm-blobs/KEY/<file name> in the sccache bucket, with the S3
# settings and credentials of withSccache() (.CI/common.groovy). Exit status 1:
# `get` found no such file; 2: any other failure.
#
# The credentials go to curl on stdin, never on a command line or in a trace,
# and -q keeps a .curlrc from turning on verbose output.
set +x
set -o pipefail

if [ $# -ne 3 ] || { [ "$1" != get ] && [ "$1" != put ]; }; then
  echo "usage: $0 get|put KEY FILE" >&2
  exit 2
fi
op=$1 key=$2 file=$3
for v in SCCACHE_ENDPOINT SCCACHE_BUCKET AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY; do
  if [ -z "${!v:-}" ]; then
    echo "$v is not set" >&2
    exit 2
  fi
done

endpoint=$SCCACHE_ENDPOINT
case $endpoint in
  *://*) ;;
  *) if [ "${SCCACHE_S3_USE_SSL:-true}" = true ]; then endpoint=https://$endpoint; else endpoint=http://$endpoint; fi ;;
esac
url="${endpoint%/}/$SCCACHE_BUCKET/wasm-blobs/$key/$(basename "$file")"

s3() {
  {
    printf 'user = "'
    printf '%s:%s' "$AWS_ACCESS_KEY_ID" "$AWS_SECRET_ACCESS_KEY" | sed 's/[\\"]/\\&/g'
    printf '"\n'
  } | curl -q -K - --aws-sigv4 "aws:amz:${SCCACHE_REGION:-auto}:s3" -sS \
      --connect-timeout 10 --max-time 600 --retry 2 -w '%{http_code}' "$@" "$url"
}

if [ "$op" = get ]; then
  code=$(s3 -o "$file.part") || code=
  case $code in
    200) mv -f "$file.part" "$file" && exit 0 ;;
    404) rm -f "$file.part"; exit 1 ;;
  esac
  rm -f "$file.part"
else
  code=$(s3 -o /dev/null -T "$file") || code=
  [ "$code" = 200 ] && exit 0
fi
echo "${op^^} $url: HTTP ${code:-none}" >&2
exit 2
