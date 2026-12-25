#!/usr/bin/env bash
# Real mail servers on this computer, for Ore to be tried against: Dovecot and Cyrus for IMAP, Postfix for
# SMTP, which hands what it takes to Dovecot. What each server says is what thousands of real ones say;
# the servers in memory that the tests use say what we think they do.
#
#   scripts/mail-servers.sh start          starts them, each with new, empty accounts
#   scripts/mail-servers.sh test [args…]   starts them, and runs the tests that need them
#   scripts/mail-servers.sh stop           stops them, and forgets what they kept
#
# For a throwaway container with Debian or Ubuntu, as root: it installs what is missing, and the servers
# run as the users their packages make. Any name signs in to Dovecot and Postfix, `user1` to `user99` to
# Cyrus, all with the password `secret`. They listen on this computer alone, behind a certificate made
# for them, which SSL_CERT_FILE has Ore trust.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
dir=${ORE_MAIL_SERVERS:-$root/target/mail-servers}
export DEBIAN_FRONTEND=noninteractive

installed() { command -v "$1" >/dev/null 2>&1; }

install_missing() {
  if ! installed dovecot || ! installed postfix || ! installed saslpasswd2; then
    apt-get update -q
    apt-get install -y -q --no-install-recommends dovecot-imapd dovecot-lmtpd postfix sasl2-bin libsasl2-modules \
      libsasl2-modules-db openssl
  fi
  # Cyrus and Dovecot refuse to be installed together: Cyrus runs from where it is unpacked.
  if [ ! -x "$dir/cyrus/root/usr/lib/cyrus/bin/master" ]; then
    mkdir -p "$dir/cyrus/debs" "$dir/cyrus/root"
    (cd "$dir/cyrus/debs" && apt-get download -q cyrus-common cyrus-imapd)
    for deb in "$dir"/cyrus/debs/*.deb; do dpkg-deb -x "$deb" "$dir/cyrus/root"; done
    # What it needs besides, as its own package lists it.
    local needs
    needs=$(dpkg-deb -f "$dir"/cyrus/debs/cyrus-common_*.deb Depends | tr ',' '\n' | sed 's/[(|].*//; s/:any//' |
      grep -E '^ *lib' | grep -vE 'clamav|sasl2-modules' | tr -d ' ')
    # shellcheck disable=SC2086 # Each word is a package.
    apt-get install -y -q --no-install-recommends $needs
  fi
  id cyrus >/dev/null 2>&1 || useradd -r -g mail -s /usr/sbin/nologin cyrus
  id oremail >/dev/null 2>&1 || useradd -r -s /usr/sbin/nologin oremail
}

make_certificate() {
  mkdir -p "$dir/ca"
  cd "$dir/ca"
  openssl req -x509 -newkey rsa:2048 -nodes -days 30 -keyout ca.key -out ca.pem -subj '/CN=Ore test CA' \
    -addext keyUsage=critical,keyCertSign 2>/dev/null
  openssl req -newkey rsa:2048 -nodes -keyout server.key -out server.csr -subj '/CN=localhost' 2>/dev/null
  printf '%s\n' subjectAltName=DNS:localhost basicConstraints=CA:FALSE extendedKeyUsage=serverAuth \
    authorityKeyIdentifier=keyid subjectKeyIdentifier=hash >extensions
  openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 30 -extfile extensions \
    -out server.pem 2>/dev/null
  cat server.pem ca.pem >chain.pem
  chmod 644 ./*
}

start_dovecot() {
  local home=$dir/dovecot
  mkdir -p "$home/run" "$home/mail"
  chown -R oremail "$home/mail"
  cat >"$home/dovecot.conf" <<CONF
protocols = imap lmtp
listen = 127.0.0.1
base_dir = $home/run
log_path = $home/log
ssl = yes
ssl_cert = <$dir/ca/chain.pem
ssl_key = <$dir/ca/server.key
mail_location = mdbox:~/mdbox
mail_home = $home/mail/%n
first_valid_uid = 1
mail_max_userip_connections = 200
auth_mechanisms = plain login
auth_username_format = %n
passdb {
  driver = static
  args = password=secret
}
userdb {
  driver = static
  args = uid=oremail gid=oremail home=$home/mail/%n
}
namespace inbox {
  inbox = yes
  separator = /
  mailbox Drafts {
    special_use = \Drafts
    auto = subscribe
  }
  mailbox Sent {
    special_use = \Sent
    auto = subscribe
  }
  mailbox Trash {
    special_use = \Trash
    auto = subscribe
  }
  mailbox Junk {
    special_use = \Junk
    auto = subscribe
  }
  mailbox Archive {
    special_use = \Archive
    auto = subscribe
  }
}
service imap-login {
  inet_listener imap {
    port = 10143
  }
  inet_listener imaps {
    port = 10993
    ssl = yes
  }
}
service auth {
  unix_listener $dir/postfix/auth {
    mode = 0666
  }
}
service lmtp {
  unix_listener $dir/postfix/lmtp {
    mode = 0666
  }
}
protocol lmtp {
  postmaster_address = postmaster@example.com
}
CONF
  dovecot -c "$home/dovecot.conf" >/dev/null 2>&1
}

start_cyrus() {
  local home=$dir/cyrus
  local bin=$home/root/usr/lib/cyrus/bin
  export LD_LIBRARY_PATH=$home/root/usr/lib/$(uname -m)-linux-gnu
  mkdir -p "$home"/{conf,spool,run}
  cat >"$home/imapd.conf" <<CONF
configdirectory: $home/conf
partition-default: $home/spool
defaultpartition: default
admins: cyrus
sasl_pwcheck_method: auxprop
sasl_auxprop_plugin: sasldb
sasl_sasldb_path: $home/conf/sasldb2
sasl_mech_list: PLAIN LOGIN
autocreate_quota: 0
autocreate_inbox_folders: Sent | Drafts | Trash | Junk | Archive
autocreate_subscribe_folders: Sent | Drafts | Trash | Junk | Archive
xlist-sent: Sent
xlist-drafts: Drafts
xlist-trash: Trash
xlist-junk: Junk
xlist-archive: Archive
altnamespace: no
unixhierarchysep: no
tls_server_cert: $dir/ca/chain.pem
tls_server_key: $dir/ca/server.key
idlesocket: $home/run/idle
CONF
  cat >"$home/cyrus.conf" <<CONF
START {
  recover cmd="$bin/ctl_cyrusdb -C $home/imapd.conf -r"
}
SERVICES {
  imap cmd="$bin/imapd -C $home/imapd.conf" listen="127.0.0.1:11143" prefork=0 maxchild=100
  imaps cmd="$bin/imapd -C $home/imapd.conf -s" listen="127.0.0.1:11993" prefork=0 maxchild=100
}
DAEMON {
  idled cmd="$bin/idled -C $home/imapd.conf"
}
CONF
  for user in $(seq -f 'user%g' 1 99); do
    printf secret | saslpasswd2 -p -c -f "$home/conf/sasldb2" "$user"
  done
  chown -R cyrus:mail "$home"/{conf,spool,run}
  (cd "$home" && setsid "$bin/master" -C "$home/imapd.conf" -M "$home/cyrus.conf" -p "$home/run/master.pid" -d \
    -L "$home/log") >/dev/null 2>&1
}

start_postfix() {
  local home=$dir/postfix
  mkdir -p "$home"/{conf,queue,data}
  chown postfix "$home/data"
  cat >"$home/conf/main.cf" <<CONF
compatibility_level = 3.6
queue_directory = $home/queue
data_directory = $home/data
command_directory = /usr/sbin
daemon_directory = /usr/lib/postfix/sbin
mail_owner = postfix
setgid_group = postdrop
inet_interfaces = loopback-only
inet_protocols = ipv4
myhostname = localhost
mydestination =
virtual_mailbox_domains = example.com
virtual_mailbox_maps = static:ok
virtual_transport = lmtp:unix:$home/lmtp
default_transport = error:nothing leaves this computer
smtpd_tls_cert_file = $dir/ca/chain.pem
smtpd_tls_key_file = $dir/ca/server.key
smtpd_sasl_type = dovecot
smtpd_sasl_path = $home/auth
smtpd_sasl_auth_enable = yes
smtpd_tls_auth_only = yes
smtpd_relay_restrictions = permit_sasl_authenticated, reject
message_size_limit = 5000000
maillog_file = /var/log/ore-postfix.log
CONF
  cat >"$home/conf/master.cf" <<CONF
10587 inet n - n - - smtpd -o smtpd_tls_security_level=encrypt
10465 inet n - n - - smtpd -o smtpd_tls_wrappermode=yes
pickup unix n - n 60 1 pickup
cleanup unix n - n - 0 cleanup
qmgr unix n - n 300 1 qmgr
tlsmgr unix - - n 1000? 1 tlsmgr
rewrite unix - - n - - trivial-rewrite
bounce unix - - n - 0 bounce
defer unix - - n - 0 bounce
trace unix - - n - 0 bounce
proxymap unix - - n - - proxymap
error unix - - n - - error
retry unix - - n - - error
lmtp unix - - n - - lmtp
anvil unix - - n - 1 anvil
postlog unix-dgram n - n - 1 postlogd
CONF
  postfix -c "$home/conf" start >/dev/null 2>&1
}

stop() {
  [ ! -e "$dir/dovecot/run/master.pid" ] || doveadm -c "$dir/dovecot/dovecot.conf" stop || true
  [ ! -e "$dir/cyrus/run/master.pid" ] || kill "$(cat "$dir/cyrus/run/master.pid")" || true
  [ ! -e "$dir/postfix/conf/main.cf" ] || postfix -c "$dir/postfix/conf" stop || true
  rm -rf "$dir"/{ca,dovecot,postfix} "$dir"/cyrus/{conf,spool,run,log}
}

start() {
  stop 2>/dev/null
  mkdir -p "$dir"
  install_missing
  make_certificate
  start_postfix
  start_dovecot
  start_cyrus
  sleep 2
  echo "started: export SSL_CERT_FILE=$dir/ca/ca.pem"
}

case ${1:-} in
start) start ;;
stop) stop ;;
test)
  shift
  start
  trap stop EXIT
  cd "$root"
  SSL_CERT_FILE=$dir/ca/ca.pem cargo test -p ore-sync --lib real -- --ignored "$@"
  ;;
*)
  sed -n '2,/^set/p' "$0" | sed '$d; s/^# \{0,1\}//'
  exit 2
  ;;
esac
