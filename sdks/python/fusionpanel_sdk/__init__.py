"""FusionPanel Python SDK (v1.0.0)
Generated deterministically from OpenAPI 3.1.0 contract.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any, Dict, Optional
from urllib.request import Request, urlopen


@dataclass
class FusionPanelConfig:
    base_url: str
    token: Optional[str] = None


class FusionPanelClient:
    """Lightweight typed client for the FusionPanel Control Plane API."""

    def __init__(self, base_url: str, token: Optional[str] = None) -> None:
        self.base_url = base_url.rstrip("/")
        self.token = token

    def _request(
        self, method: str, path: str, payload: Optional[Dict[str, Any]] = None
    ) -> Dict[str, Any]:
        headers = {"Content-Type": "application/json"}
        if self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        data = json.dumps(payload).encode("utf-8") if payload is not None else None
        req = Request(f"{self.base_url}{path}", data=data, headers=headers, method=method)
        with urlopen(req) as resp:  # noqa: S310
            return json.loads(resp.read().decode("utf-8"))

    def get_openapi_spec(self) -> Dict[str, Any]:
        return self._request("GET", "/v1/openapi.json")

    def run_drift_check(self) -> Dict[str, Any]:
        return self._request("POST", "/v1/contracts/drift-check", {})

    def list_nodes(self) -> Dict[str, Any]:
        return self._request("GET", "/v1/nodes")

    def list_websites(self) -> Dict[str, Any]:
        return self._request("GET", "/v1/websites")

    def list_databases(self) -> Dict[str, Any]:
        return self._request("GET", "/v1/databases")

    def list_dns_zones(self) -> Dict[str, Any]:
        return self._request("GET", "/v1/dns/zones")

    def list_containers(self) -> Dict[str, Any]:
        return self._request("GET", "/v1/containers")

    def plan_terraform(self, fmt: str, content: str) -> Dict[str, Any]:
        return self._request(
            "POST",
            "/v1/contracts/terraform/plan",
            {"format": fmt, "content": content},
        )


__all__ = ["FusionPanelClient", "FusionPanelConfig"]
__version__ = "1.0.0"
