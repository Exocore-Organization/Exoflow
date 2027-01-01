#!/usr/bin/env bash
# Run on the host. Transfer only host.pem to your client over a trusted channel.
set -euo pipefail
umask 077
addr=${1:-127.0.0.1}
python3 -c 'import sys, ipaddress; ip=ipaddress.ip_address(sys.argv[1]); assert not ip.is_unspecified and not ip.is_multicast and "%" not in sys.argv[1]' "$addr"
root=${EXOFLOW_HOME:-${EXOFLOW_DATA_DIR:-${EXOCODE_HOME:-$HOME/exocore/exoflow}}}
dir="$root/remote"
[[ $dir == /* && ! -L $dir ]] || exit 2
mkdir -p "$dir"
cd "$dir"
[[ ! -e host.key && ! -e host.pem ]] || { echo "Existing identity left unchanged." >&2; exit 1; }
stage=$(mktemp -d .identity.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
openssl req -x509 -nodes -newkey ec -pkeyopt ec_paramgen_curve:P-256 -days 365 -subj '/CN=ExoFlow Agent' -addext "subjectAltName=IP:$addr" -addext 'basicConstraints=critical,CA:FALSE' -addext 'extendedKeyUsage=serverAuth' -keyout "$stage/host.key" -out "$stage/host.pem"
ln "$stage/host.key" host.key
ln "$stage/host.pem" host.pem
printf 'Trust this certificate only on the owner device: %s/host.pem\n' "$dir"
openssl x509 -in host.pem -noout -fingerprint -sha256
