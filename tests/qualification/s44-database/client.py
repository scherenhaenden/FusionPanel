#!/usr/bin/env python3
"""Hosted-only database client bridge to the workflow's disposable services."""
import os
import pathlib
import subprocess
import sys

if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
    raise SystemExit("Hosted fixture required")
name = pathlib.Path(sys.argv[0]).name
clients = {"psql": ("FP_PG_CONTAINER", "PGPASSWORD", "psql"),
           "pg_dump": ("FP_PG_CONTAINER", "PGPASSWORD", "pg_dump"),
           "mysql": ("FP_MARIA_CONTAINER", "MYSQL_PWD", "mariadb"),
           "mariadb": ("FP_MARIA_CONTAINER", "MYSQL_PWD", "mariadb"),
           "mariadb-dump": ("FP_MARIA_CONTAINER", "MYSQL_PWD", "mariadb-dump")}
if name not in clients:
    raise SystemExit("Unknown client")
container_var, password_var, program = clients[name]
container = os.environ[container_var]
if not container.isalnum():
    raise SystemExit("Invalid service identifier")
args = sys.argv[1:]
source = destination = None
if name == "pg_dump" and "-f" in args:
    index = args.index("-f")
    destination = args[index + 1]
    del args[index:index + 2]
if name == "psql" and "-f" in args:
    index = args.index("-f")
    source = open(args[index + 1], "rb")
    args[index + 1] = "-"
command = ["docker", "exec", "-i", "-e", password_var, container, program, *args]
try:
    if destination:
        with open(destination, "wb") as output:
            result = subprocess.run(command, stdin=source, stdout=output, check=False)
    else:
        result = subprocess.run(command, stdin=source, check=False)
finally:
    if source:
        source.close()
raise SystemExit(result.returncode)
