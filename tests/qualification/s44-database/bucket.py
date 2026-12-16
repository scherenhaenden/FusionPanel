#!/usr/bin/env python3
"""Create the isolated MinIO bucket using an independently signed S3 request."""
import datetime
import hashlib
import hmac
import os
import urllib.parse
import urllib.request

if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
    raise SystemExit("Hosted fixture required")
endpoint = os.environ["FP_S44_S3_ENDPOINT"]
parsed = urllib.parse.urlsplit(endpoint)
if parsed.scheme != "http" or parsed.hostname != "127.0.0.1" or not parsed.port:
    raise SystemExit("Loopback endpoint required")
access, secret = os.environ["FP_S44_S3_ACCESS"], os.environ["FP_S44_S3_SECRET"]
now = datetime.datetime.now(datetime.timezone.utc)
date, timestamp = now.strftime("%Y%m%d"), now.strftime("%Y%m%dT%H%M%SZ")
empty = hashlib.sha256(b"").hexdigest()
uri = "/fp-s44-backups"
headers = f"host:{parsed.netloc}\nx-amz-content-sha256:{empty}\nx-amz-date:{timestamp}\n"
signed = "host;x-amz-content-sha256;x-amz-date"
canonical = f"PUT\n{uri}\n\n{headers}\n{signed}\n{empty}"
scope = f"{date}/us-east-1/s3/aws4_request"
message = f"AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{hashlib.sha256(canonical.encode()).hexdigest()}"
def mac(key, value):
    return hmac.new(key, value.encode(), hashlib.sha256).digest()
key = mac(mac(mac(mac(("AWS4" + secret).encode(), date), "us-east-1"), "s3"), "aws4_request")
signature = hmac.new(key, message.encode(), hashlib.sha256).hexdigest()
request = urllib.request.Request(endpoint + uri, data=b"", method="PUT", headers={
    "x-amz-date": timestamp, "x-amz-content-sha256": empty,
    "Authorization": f"AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={signed}, Signature={signature}"})
with urllib.request.urlopen(request, timeout=10) as response:
    if response.status not in (200, 204):
        raise SystemExit("Bucket creation failed")
