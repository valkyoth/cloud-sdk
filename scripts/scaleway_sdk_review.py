"""Exact December 2026 review of 137 SDK-only routes outside the first Go supplement.

This is a finite source denominator. No entry establishes public direct HTTP support,
customer eligibility, an implementation, or approval to execute a request.
"""

from __future__ import annotations

from dataclasses import dataclass

from scaleway_sdk_surface import require

DOCS = "https://www.scaleway.com/en/docs/"
GO = "https://github.com/scaleway/scaleway-sdk-go/"
CLI = "https://github.com/scaleway/scaleway-cli/releases/tag/"
GUIDES = "https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/"
LINKING = DOCS + "dedibox-scaleway/service-definition/dedibox-scaleway-linking/"
RPN = DOCS + "dedibox-rpn/quickstart/"
RELEASE_140 = GO + "releases/tag/v1.40.0"
EDGE = DOCS + "edge-services/concepts/"
VPS = GUIDES + "dedibox-vps/faq.mdx#L112"
SECRET = DOCS + "secret-manager/concepts/"


@dataclass(frozen=True)
class Review:
    code: str
    owner: int | None
    constraint: str
    reference: str
    deprecated: bool = False


def decisions() -> dict[tuple[str, str, str], tuple[Review, str]]:
    """Bind exact package, receiver, verb and exported names. No package-wide admission."""
    result = {}

    def add(package: str, receiver: str, code: str, owner: int | None, actions: str,
            condition: str, source: str = "", *, deprecated: bool = False) -> None:
        for part in actions.split(";"):
            verb, *names = part.split()
            require(names and verb in {"GET", "POST", "PUT", "DELETE", "PATCH"}, "invalid reviewed verb")
            for name in names:
                identity = (package, receiver, name)
                require(identity not in result, "overlapping SDK review")
                result[identity] = Review(code, owner, condition, source, deprecated), verb

    add("autoscaling/v1alpha2", "API", "legacy-logs", 20, "GET ListLogs",
        "Deprecated; group, zone and token pagination only. No replacement or shutdown date inferred.",
        DOCS + "instances/api-cli/getting-started-autoscaling-groups/", deprecated=True)
    add("billing/v2", "API", "budgets", 17,
        "GET ListBudgets GetBudget; POST CreateBudget; PATCH UpdateBudget; DELETE DeleteBudget",
        "Bind the billing organization and currency. Limits use whole invoice units, not fractional money.",
        GUIDES + "billing/finops/use-billing-alerts.mdx")
    add("billing/v2", "API", "alerts", 17,
        "POST CreateBudgetAlert; PATCH UpdateBudgetAlert; DELETE DeleteBudgetAlert",
        "Verify budget ownership. Notification thresholds do not cap spend.", GO + "pull/3134")
    add("billing/v2", "API", "notifications", 17,
        "POST CreateBudgetAlertNotification; PATCH UpdateBudgetAlertNotification; DELETE DeleteBudgetAlertNotification",
        "Verify alert authority and recipients. Select exactly one recipient channel on writes; redact destinations.",
        GO + "pull/3134")
    add("billing/v2", "ElectronicBillingAPI", "electronic-billing", 17,
        "GET ListElectronicAddresses GetElectronicAddress; POST CreateElectronicAddress; "
        "PATCH UpdateElectronicAddress; DELETE DeleteElectronicAddress",
        "Check electronic invoicing eligibility, organization and effective dates separately from budget access.",
        GO + "pull/3266")

    dataviz = "dataviz/v1alpha1"
    add(dataviz, "API", "grafana-deployment", 64,
        "GET GetDeployment ListDeployments ListVersions ListNodeTypes; POST CreateDeployment; "
        "PATCH UpdateDeployment; DELETE DeleteDeployment",
        "Managed Grafana in fr-par. Verify enrollment, project, plan, volume and costs. Not a Cockpit alias.",
        RELEASE_140)
    add(dataviz, "API", "grafana-upgrade", 64, "POST UpgradeDeployment",
        "Confirm capacity and charges. Select either node count or volume size, never both.", RELEASE_140)
    add(dataviz, "API", "grafana-endpoints", 64, "POST CreateEndpoint; DELETE DeleteEndpoint",
        "Verify deployment and network authority. Distinguish public exposure and private attachment.", RELEASE_140)
    add(dataviz, "API", "grafana-users", 64, "GET ListUsers; POST CreateUser; PATCH UpdateUser; DELETE DeleteUser",
        "Deployment administrator only; protect supplied passwords. Not a platform login or session flow.", RELEASE_140)
    add(dataviz, "API", "grafana-certificates", 64,
        "GET DownloadDeploymentCertificateAuthority ListCertificates GetCertificate; "
        "POST CreateCertificate; DELETE DeleteCertificate",
        "Deployment-scoped certificate lifecycle. Bound and redact files; confirm before revocation.",
        GO + "releases/tag/v1.41.0")

    dedibox = "dedibox/v1"
    add(dedibox, "BillingAPI", "dedibox-billing", 39,
        "GET ListInvoices GetInvoice DownloadInvoice ListRefunds GetRefund DownloadRefund CanOrder",
        "Verify existing Dedibox entitlement, billing authority and integer IDs. Protect financial files. "
        "CanOrder does not authorize an order.", LINKING)
    add(dedibox, "IPv6BlockAPI", "ipv6-read", 39,
        "GET GetIPv6BlockQuotas ListIPv6Blocks GetIPv6Block ListIPv6BlockSubnetsAvailable",
        "Confirm Dedibox project and quota. GetIPv6Block selects the first block, not a path ID.", LINKING)
    add(dedibox, "IPv6BlockAPI", "ipv6-change", 40,
        "POST CreateIPv6Block CreateIPv6BlockSubnet; PATCH UpdateIPv6Block; DELETE DeleteIPv6Block",
        "Confirm allocation, quota, subnet ownership and routing consequences before changing IPv6.", LINKING)
    add(dedibox, "RpnAPI", "rpn-capability", 39, "GET ListRpnServerCapabilities GetRpnStatus",
        "Require eligible Dedibox equipment. Keep RPN v1 and v2 group IDs distinct.", RPN)
    san = DOCS + "dedibox-rpn/how-to/connect-rpn-san/"
    add(dedibox, "RpnSanAPI", "rpn-san-read", 39, "GET ListRpnSans GetRpnSan ListIPs ListAvailableIPs",
        "Verify SAN entitlement and private RPN connectivity. Treat access lists as sensitive.", san)
    add(dedibox, "RpnSanAPI", "rpn-san-change", 40, "POST CreateRpnSan AddIP; DELETE DeleteRpnSan RemoveIP",
        "Verify order costs, data-loss intent and changes to IP access. Confirm RPN generation compatibility.", san)
    add(dedibox, "RpnV1API", "rpn-v1-read", 39,
        "GET ListRpnGroups GetRpnGroup ListRpnGroupMembers ListRpnCapableServers ListRpnCapableSanServers "
        "ListRpnInvites", "Require RPN v1 resources. Distinguish group, server, invitation and member IDs.", RPN)
    add(dedibox, "RpnV1API", "rpn-v1-change", 40,
        "POST CreateRpnGroup RpnGroupInvite LeaveRpnGroup AddRpnGroupMembers AcceptRpnInvite RefuseRpnInvite; "
        "PATCH UpdateRpnGroupName; DELETE DeleteRpnGroup DeleteRpnGroupMembers",
        "Confirm group authority and cross-account invitation or membership effects on private reachability.", RPN)
    add(dedibox, "RpnV2API", "rpn-v2-read", 39,
        "GET ListRpnV2Groups ListRpnV2Members GetRpnV2Group ListRpnV2CapableResources ListRpnV2GroupLogs",
        "Require RPN v2 capable resources; logs and group membership are account-scoped.", RPN)
    add(dedibox, "RpnV2API", "rpn-v2-change", 40,
        "POST CreateRpnV2Group AddRpnV2Members EnableRpnV2GroupCompatibility DisableRpnV2GroupCompatibility; "
        "PATCH UpdateRpnV2GroupName UpdateRpnV2VlanForMembers; DELETE DeleteRpnV2Group DeleteRpnV2Members",
        "Confirm group membership, VLAN and v1 compatibility effects. Member VLAN accepts 0 through 3967.", RPN)

    edge = "edge_services/v1beta1"
    add(edge, "API", "edge-search", 34,
        "GET ListPipelinesWithStages SearchBackendStages SearchWafStages SearchRouteRules",
        "Restrict searches to authorized pipelines and projects. Do not infer stage mutation rights.", EDGE)
    add(edge, "API", "edge-vpc", 34,
        "GET GetVPCEndpoint ListVPCEndpoints; POST CreateVPCEndpoint; DELETE DeleteVPCEndpoint; "
        "PUT SetPipelineVPCEndpoints",
        "Verify endpoint eligibility and private network, region and pipeline ownership. PUT sets the endpoint list.",
        EDGE)
    add(edge, "API", "edge-validate", 34, "POST CheckDomain CheckPEMChain CheckLBOrigin",
        "Authorized domain or origin configuration only. Protect PEM inputs. Validation is not a grant.", EDGE)
    add("iam/v1alpha1", "API", "federation-metadata", 16, "POST ParseSamlMetadata",
        "Parse customer-supplied federation configuration only. Bound the file; parsing does not establish trust.",
        DOCS + "iam/user-provisioning/set-up-identity-federation/")
    add("instance/v1", "API", "legacy-block", 19, "POST PlanBlockMigration ApplyBlockMigration",
        "Hidden from docs; require confirmed legacy migration eligibility. Plan one volume or snapshot before "
        "apply; protect the matching validation key. Not a general Block Storage API.", GO + "pull/2058")
    add("instance/v2alpha1", "API", "spot", 20, "POST StartSpotServer",
        "Confirm eligible zone, server, pricing and interruption risk. No fallback to regular start.",
        CLI + "v2.69.0")
    add("lb/v1", "ZonedAPI", "ipam-transfer", 36, "POST TransferToIpam",
        "Zoned LB flexible IP only. Verify authority and eligibility before irreversible transfer to IPAM.")
    add("secret/v1beta1", "API", "secret-metadata", 68, "GET BrowseSecrets ListTags ListSecretTypes",
        "Metadata only. Bind project and region. BrowseSecrets mentions organization scope in prose but "
        "neither generated request binds organization_id. Do not invent it.", SECRET)
    add("vpc/v2", "API", "legacy-routes", 31, "POST EnableCustomRoutesPropagation",
        "Confirm legacy VPC routing state and network effects. Cannot be undone; not a new-VPC default.",
        GUIDES + "vpc/reference-content/understanding-routing.mdx#L77")
    add("vps/v1", "VpsAPI", "vps-read", 39, "GET ListServers GetServer ListOffers GetOffer ListOS ListLocations",
        "Separate VPS eligibility, not Dedibox or Instance authority. Supply exactly one scope for ListServers.",
        RELEASE_140)
    add("vps/v1", "VpsAPI", "vps-lifecycle", 40,
        "POST CreateServer ChangeServerHostname ManageServerPower ReinstallServer; DELETE DeleteServer",
        "Verify VPS entitlement, project, location and order costs. Require explicit destructive intent.", VPS)
    add("vps/v1", "VpsAPI", "vps-admin", 40, "POST ChangeServerPassword",
        "Authorized VPS administrator only. Protect the new root password; no login or credential retrieval.", VPS)

    add("domain/v2beta1", "UnauthenticatedRegistrarAPI", "debug-only", None, "GET GetServiceInfo",
        "The generated client returns ServiceInfo, diagnostic metadata not intended for application reliance.",
        "https://github.com/scaleway/scaleway-sdk-python/blob/50a9355af28be8ff96c49e2db36ecbe334da2436/"
        "scaleway-core/scaleway_core/bridge/serviceinfo.py")
    add("domain/v2beta1", "UnauthenticatedRegistrarAPI", "domain-console", None,
        "GET SearchAvailableDomainsConsole", "Console-specific domain search, not a generic customer contract.")
    add("iam/v1alpha1", "API", "platform-credential", None, "POST CreateJWT",
        "Platform credential issuance outside this supplemental scope.")
    add("iam/v1alpha1", "API", "platform-authenticator", None,
        "POST StartUserWebAuthnRegistration FinishUserWebAuthnRegistration; GET ListUserWebAuthnAuthenticators; "
        "PATCH UpdateWebAuthnAuthenticator; DELETE DeleteWebAuthnAuthenticator",
        "Platform login authenticator lifecycle outside this supplemental scope.")
    add("instance/v1", "API", "unexported", None, "PUT setServer",
        "Unexported Go method and underscored Python helper, not a customer API.")
    add("jobs/v1alpha1", "API", "console-only", None, "GET ListJobsResources GetJobsLimits",
        "SDK explicitly identifies the console as the intended caller.")
    add("jobs/v1alpha2", "API", "console-only", None, "GET ListJobResources GetJobLimits",
        "SDK explicitly identifies the console as the intended caller.")
    add("k8s/v1", "API", "node-installer", None, "GET GetNodeMetadata; POST AuthExternalNode",
        "SDK explicitly identifies the node installer, not end users, as the intended caller.")
    require(len(result) == 137, "incomplete experimental SDK review")
    return result
