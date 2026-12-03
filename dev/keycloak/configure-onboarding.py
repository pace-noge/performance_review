"""Configure the local development realm without recreating its accounts."""
import json
import os
import re
import sys
from urllib.parse import urlencode
from urllib.request import Request, urlopen

HOST = "http://127.0.0.1:8180"
REALM = "/admin/realms/employee-performance"
CLIENT_ID = os.environ.get("ONBOARDING_KEYCLOAK_CLIENT_ID", "employee-onboarding")
CLIENT_SECRET = os.environ.get("ONBOARDING_KEYCLOAK_CLIENT_SECRET")
ui_origin = os.environ.get("ONBOARDING_DEV_UI_ORIGIN", "http://127.0.0.1:5173")
if not re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}", ui_origin):
    sys.exit("ONBOARDING_DEV_UI_ORIGIN must be a local 127.0.0.1 origin with a port.")
CONTINUE = ui_origin + "/invitations"
callback = os.environ.get("ONBOARDING_DEV_CALLBACK", "http://127.0.0.1:3000/auth/callback")
if not re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}/auth/callback", callback):
    sys.exit("ONBOARDING_DEV_CALLBACK must be a local 127.0.0.1 /auth/callback URL.")
if CLIENT_ID in ("employee-performance", "realm-management"):
    sys.exit("Use a dedicated onboarding client ID.")
if not CLIENT_SECRET or len(CLIENT_SECRET) < 24:
    sys.exit("Set ONBOARDING_KEYCLOAK_CLIENT_SECRET to a random secret of at least 24 characters.")

admin_token = urlencode({
    "client_id": "admin-cli", "grant_type": "password",
    "username": "dev-admin",
    "password": os.environ.get("KEYCLOAK_DEV_ADMIN_PASSWORD", "employee_performance_local_only"),
}).encode()
with urlopen(HOST + "/realms/master/protocol/openid-connect/token", admin_token, timeout=10) as response:
    token = json.load(response)["access_token"]

def request(path, method="GET", body=None):
    data = json.dumps(body).encode() if body is not None else None
    headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
    with urlopen(Request(HOST + REALM + path, data, headers, method=method), timeout=10) as response:
        return json.load(response) if response.status == 200 else None

request("", "PUT", {
    "displayName": "Employee Performance",
    "loginTheme": "employee-performance",
    "emailTheme": "employee-performance",
    "duplicateEmailsAllowed": False,
    "loginWithEmailAllowed": True,
    "registrationAllowed": False,
    "resetPasswordAllowed": True,
    "smtpServer": {"host":"mailpit", "port":"1025", "from":"accounts@example.test"},
})
profile = request("/users/profile")
attributes = profile.get("attributes", [])
if not any(item["name"] == "ep_provisioned" for item in attributes):
    attributes.append({
        "name": "ep_provisioned",
        "permissions": {"view": ["admin"], "edit": ["admin"]},
    })
    profile["attributes"] = attributes
    request("/users/profile", "PUT", profile)

def client(client_id):
    query = urlencode({"clientId": client_id})
    return next((item for item in request("/clients?" + query) if item["clientId"] == client_id), None)

browser = client("employee-performance")
redirects = browser.get("redirectUris", [])
allowed = list(dict.fromkeys([*redirects, CONTINUE, callback]))
if allowed != redirects:
    request("/clients/" + browser["id"], "PUT", {"redirectUris": allowed})

service = client(CLIENT_ID)
config = {
    "clientId": CLIENT_ID, "secret": CLIENT_SECRET, "enabled": True, "protocol": "openid-connect",
    "publicClient": False, "serviceAccountsEnabled": True, "standardFlowEnabled": False,
    "directAccessGrantsEnabled": False, "implicitFlowEnabled": False,
}
if service:
    request("/clients/" + service["id"], "PUT", config)
else:
    request("/clients", "POST", config)
service = client(CLIENT_ID)
scopes = request("/client-scopes")
admin_scope = next((scope for scope in scopes if scope["name"] == "kc-admin-api"), None)
if admin_scope:
    request("/clients/" + service["id"] + "/default-client-scopes/" + admin_scope["id"], "PUT")
account = request("/clients/" + service["id"] + "/service-account-user")
management = client("realm-management")
role = request("/clients/" + management["id"] + "/roles/manage-users")
request("/users/" + account["id"] + "/role-mappings/clients/" + management["id"], "POST", [role])
print("Local Keycloak onboarding configured.")
