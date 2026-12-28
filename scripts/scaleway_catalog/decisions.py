"""Reviewed constraints not fully expressed by the public OpenAPI documents."""

from .iam import REQUIRED as IAM

from .iam_security import REQUIRED as IAM_SECURITY

from .commercial import REQUIRED as COMMERCIAL

from .compute import REQUIRED as COMPUTE

from .storage import REQUIRED as STORAGE

from .images import REQUIRED as IMAGES

from .vpc import REQUIRED as VPC

from .gateways import REQUIRED as GATEWAYS

from .interlink import REQUIRED as INTERLINK

from .edge import REQUIRED as EDGE

from .lb import REQUIRED as LB

from .metal import REQUIRED as METAL

from .dedicated import REQUIRED as DEDICATED

from .apple import REQUIRED as APPLE

from .kube import REQUIRED as KUBE

from .serverless import REQUIRED as SERVERLESS

from .rdb import REQUIRED as RDB

from .redis import REQUIRED as REDIS

from .mongodb import REQUIRED as MONGODB

from .opensearch import REQUIRED as OPENSEARCH

from .streams import REQUIRED as STREAMS

from .analytics import REQUIRED as ANALYTICS

from .mnq import REQUIRED as MNQ

from .rabbitmq import REQUIRED as RABBITMQ

from .iot import REQUIRED as IOT

from .dns import REQUIRED as DNS

from .hosting import REQUIRED as HOSTING

from .email import REQUIRED as EMAIL

from .mailbox import REQUIRED as MAILBOX

from .monitoring import REQUIRED as MONITORING

from .audit import REQUIRED as AUDIT

from .vault import REQUIRED as VAULT

from .qaas import REQUIRED as QAAS

from .inference import REQUIRED as INFERENCE

# Required payload fields for typed constructors. OpenAPI "required" and
# required method/path/query parameters remain additive and never relaxed.
REQUIRED = {
    **INFERENCE,
    **QAAS,
    **VAULT,
    **AUDIT,
    **MONITORING,
    **MAILBOX,
    **EMAIL,
    **HOSTING,
    **DNS,
    **IOT,
    **RABBITMQ,
    **MNQ,
    **ANALYTICS,
    **STREAMS,
    **OPENSEARCH,
    **MONGODB,
    **REDIS,
    **RDB,
    **SERVERLESS,
    **KUBE,
    **APPLE,
    **DEDICATED,
    **METAL,
    **LB,
    **EDGE,
    **INTERLINK,
    **GATEWAYS,
    **VPC,
    **IMAGES,
    **STORAGE,
    **COMPUTE,
    **COMMERCIAL,
    **IAM_SECURITY,
    **IAM,
    "account/v3/ContractApi/CheckContractSignature": "organization_id contract_type contract_name",
    "account/v3/ContractApi/CreateContractSignature": "organization_id contract_type contract_name validated",
    "account/v3/ProjectApi/CreateProject": "organization_id name",
    "account/v3/ProjectApi/DeleteProjectWithResources": "project_name",
    "account/v3/ProjectApi/SetProjectQualification": "qualification",
    "annotations/v1/Api/CreateBinding": "target_srn value_id",
    "annotations/v1/Api/CreateKey": "organization_id name",
    "annotations/v1/Api/CreateValue": "key_id name",
}
