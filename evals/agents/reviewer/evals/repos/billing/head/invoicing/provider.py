import json
import urllib.parse
import urllib.request


class ProviderClient:
    def __init__(self, base_url, api_key, opener=urllib.request.urlopen):
        self.base_url = base_url.rstrip("/")
        self.api_key = api_key
        self.opener = opener

    def _get(self, path, **params):
        url = f"{self.base_url}{path}"
        if params:
            url = f"{url}?{urllib.parse.urlencode(params)}"
        request = urllib.request.Request(url, headers={"Authorization": f"Bearer {self.api_key}"})
        with self.opener(request, timeout=10) as response:
            return json.load(response)

    def get_payment(self, payment_id):
        return self._get(f"/v1/payments/{urllib.parse.quote(payment_id, safe='')}")

    def list_payments(self, created_after):
        body = self._get("/v1/payments", created_after=created_after.isoformat())
        return body["data"]
