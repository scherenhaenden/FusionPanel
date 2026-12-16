"""Loopback-only SFTP server for the hosted Restic acceptance fixture."""
import asyncio
import os
from pathlib import Path
import sys

import asyncssh


class FixtureServer(asyncssh.SSHServer):
    def begin_auth(self, username):
        return True

    def public_key_auth_supported(self):
        return True

    def validate_public_key(self, username, key):
        return username == "fixture" and key == allowed_key


async def main():
    global allowed_key
    host_key, public_key, root, port_file = sys.argv[1:]
    allowed_key = asyncssh.read_public_key(public_key)
    root = os.fsencode(Path(root).resolve(strict=True))
    listener = await asyncssh.create_server(
        FixtureServer,
        "127.0.0.1",
        0,
        server_host_keys=[host_key],
        sftp_factory=lambda channel: asyncssh.SFTPServer(channel, chroot=root),
        config=None,
    )
    Path(port_file).write_text(str(listener.get_port()), encoding="ascii")
    await listener.wait_closed()


if __name__ == "__main__":
    asyncio.run(main())
