#!/usr/bin/env python3
"""Scaleway top-level JSON body presence decisions. No transport, defaults or raw edits."""

from __future__ import annotations

from provider_drift_model import canonical_sha256
from scaleway_compatibility import require
from scaleway_control_wire import body_groups
from scaleway_ownership import operation_key
from scaleway_pagination import deref
from scaleway_required_review import ADD, CANDIDATES, HOLD, PROSE
from scaleway_source_fetch import InventoryError


def body(schema: dict, op: dict) -> dict:
    """Resolve the object carrying the body fields; never count path/query fields."""
    envelope = deref(schema, op.get("requestBody", {}))
    part = envelope.get("content", {}).get("application/json")
    return deref(schema, part["schema"]) if part else {}


def label(entry: dict) -> str:
    """Distinguish public and experimental documents sharing an interface."""
    name = "/".join(entry[k] for k in ("family", "version", "interface"))
    return name + ("#experimental" if entry.get("experimental") else "")


def source_digest(entry: dict, schema: dict) -> str:
    """Seal the admitted routes, introductions, requests, samples and referenced defaults."""
    records, refs = [], {}
    for row in entry["operations"]:
        method, path = row["method"], row["path"]
        op = schema["paths"][path][method.lower()]
        require(op["operationId"] == row["operation_id"], "body review: operation ID changed")
        # No request or root reference indirection in this snapshot. Include
        # referenced enum defaults, not unrelated response graphs or ownership.
        request = op.get("requestBody", {})
        part = request.get("content", {}).get("application/json", {})
        root = part.get("schema", {})
        require("$ref" not in request and "$ref" not in root, "unreviewed body indirection")
        for prop in root.get("properties", {}).values():
            if "$ref" in prop and prop["$ref"] not in refs:
                target = deref(schema, prop)
                attrs = ("type", "default", "enum", "description", "readOnly", "deprecated")
                refs[prop["$ref"]] = {k: target[k] for k in attrs if k in target}
        records.append([op["operationId"], method, path, op.get("deprecated"), op.get("summary"),
                        op.get("description"), op.get("x-codeSamples"), request])
    records.sort(key=lambda r: r[0])
    return canonical_sha256([label(entry), entry["schema_url"], schema.get("info"), records, refs])


def _review(key: str, schema: dict, node: dict) -> dict[str, str]:
    candidates, prose = CANDIDATES.get(key, {}), PROSE.get(key, {})
    require(candidates.keys().isdisjoint(prose), f"conflicting presence decisions: {key}")
    decisions = candidates | prose
    properties = node.get("properties", {})
    require(decisions.keys() <= properties.keys(), f"absent reviewed field: {key}")
    require(set(decisions.values()) <= ADD | HOLD, f"unknown presence decision: {key}")
    grouped = {f for groups in body_groups(node).values() for group in groups for f in group}
    require(decisions.keys().isdisjoint(grouped | set(node.get("required", []))),
            f"declared or alternative field cannot be supplemented: {key}")
    for name, reason in decisions.items():
        if reason not in ADD:
            continue
        direct = properties[name]
        shape = deref(schema, direct)
        require(not any(field.get("readOnly") or field.get("deprecated") or "x-one-of" in field
                        for field in (direct, shape)), f"non-input or conditional field: {key}.{name}")
        # Both endpoints explicitly require the input despite a default on a
        # referenced enum. No type-wide exception, even for "unknown" values.
        if "default" in direct or "default" in shape:
            require((key, name, reason, shape.get("default")) in {
                ("rdb/v1/Api/SetPrivilege", "permission", "privilege", "readonly"),
                ("functions/v1beta1/Api/CreateFunction", "runtime", "runtime", "unknown_runtime"),
            }, f"unreviewed default: {key}.{name}")
    return decisions


def required_fields(entry: dict, schema: dict, row: dict, op: dict) -> set[str]:
    """Additional top-level names only. Pass the original or enriched schema and its operation."""
    try:
        require(entry["disposition"] == "supported" and entry["interface"] != "OpenaiApi",
                "body presence review is for supported control operations only")
        key = operation_key(entry, row)
        require(row in entry["operations"], f"operation outside presence review: {key}")
        actual = schema["paths"][row["path"]][row["method"].lower()]
        require(isinstance(op, dict) and (op is actual or canonical_sha256(op) == canonical_sha256(actual)),
                f"wrong operation for body presence review: {key}")
        admitted = DOCUMENTS.get(label(entry))
        require(admitted and source_digest(entry, schema) in admitted, f"body review needed: {key}")
        decisions = _review(key, schema, body(schema, op))
        return {name for name, reason in decisions.items() if reason in ADD}
    except (KeyError, TypeError, AttributeError, IndexError, RecursionError) as error:
        raise InventoryError("invalid input for Scaleway body presence review") from error


# Both exact C3 and exact C14/15 projections are accepted. No projection
# annotations are stripped or trusted to reconstruct an alleged original.
DOCUMENTS = {
    "account/v3/ContractApi": {"444fab0bef570114126cb90c7369db1b0034ae1543eded15d7316e73fb25aa1b"},
    "account/v3/ProjectApi": {"fb5e10531f8f8b28a9e42126eaac46713d2846f1943b2171381721a8cb2727a1"},
    "annotations/v1/Api": {"69ba53647bed8e2b3c5401a899a009a6af56d85e32a477bb9aac8fdf816a4d40"},
    "apple_silicon/v1alpha1/Api": {
        "a8491401c7b46fa3032b8c7f24854e8e79a5033f52312499c405c104d2cb921e",
        "ded5449f0e5c9467d4054d9216a1a3dcb6decfb0cee495fdaacb6457cef4ab50",
    },
    "apple_silicon/v1alpha1/PrivateNetworkApi": {
        "50c061004b16e4d3980b8009d4f69c80d0fc8df45b5b1b746b5e10de3f295550",
        "3845da757936ead4dc36eee4e6231d2c4dc706d4a89a3823fbe39c93008f334e",
    },
    "artifactregistry/v1alpha1/Api#experimental": {"8b7d5ea7b5e2fbc762aa7265a87b7aff77074805ec3e9295323731d42d7ab42f"},
    "audit_trail/v1alpha1/Api": {"c01da82a09087cf8f98efda02e81e55d25e342909f4d3539c1befcd9f57e3dd5"},
    "autoscaling/v1alpha2/Api": {
        "34e1b245434e4c7afb4b0fafb2aaf066cf3ee520d8613e31962c9504c5e24e09",
        "c03423e189eb8e356f514c9902bee2f5db8ddf70e21a892e80399f94336b4932",
    },
    "autoscaling/v1alpha2/Api#experimental": {"5ca3df64163673efff1890c0c08ddfc8c31db01f65e922fedd9da67be713f8be"},
    "baremetal/v1/Api": {
        "588c8f592401f8155e84fb66b50704d14c649735638f1601bfcb319e0e4ba502",
        "5c7f936719d63521ade55181e68902a23f22c3c36be13f43633627894936ba53",
    },
    "baremetal/v1/PrivateNetworkApi": {"db64d47efe80cb480c5f3b85afdd223e2054b604704ecfe324c4ad68994623dd"},
    "baremetal/v3/PrivateNetworkApi": {
        "a52da23010b49a9c32005984e5748522e53c0cc02d1aa3798cc62507c6552337",
        "4d7f84bb733879c835995448e1a0428ade5c2093109c2c363d0542a4cf286f90",
    },
    "billing/v2/Api#experimental": {"91de44ad4b45b9fd90488854577274c0cf58d78a38411a6a04a93ad054f0113c"},
    "billing/v2/ElectronicBillingApi#experimental": {
        "aa67b0d0a0747f30af14e4b1788527ee3b0479c262d742de03d8b3e0bfecadd7",
    },
    "billing/v2beta1/Api": {"c6e936fe1c96988d04a1746f81d0a22cb768d12b022a2cfb623c6f8ebb5057d0"},
    "billing/v2beta1/FinOpsApi": {"880d7ff69d11bd4d06ea2bb1e9a2687b3423c65689a0c1f95784a0fbb08612ed"},
    "block/v1/Api": {
        "f643f4ae2c48427a4896cf87997f4f1a11d8a2aa878f7c7757527d96b3b1f740",
        "41f78a65cc4eddb02a0fdd84a82c88650e11c5a277261e7857f0177ed778cd1b",
    },
    "block/v1alpha1/Api": {
        "bb1221951e7ff2d2a1b7ade06aff25341a15b3d7545fad1b0884077f9ce39806",
        "a99d9eed4de3fc2539f271e508ae15288a7aa90b339074b1942c8136280c6a35",
    },
    "cockpit/v1/GlobalApi": {"b1c0f21eb08102c39a2925df10dca8bd7345e6b6ab5f60967329b2ebf54ece0f"},
    "cockpit/v1/RegionalApi": {
        "e57455de178ce69605785d4f5273de7b9c94d8ab115603213c60940946ebb9c1",
        "1ccaa75f5977c24677e595c9ac33cc727ec2e4a69a44d4c3ede94ab26420e4f2",
    },
    "containers/v1/Api": {
        "dd54ec2ffbaa78819efccb6b034f2ebe94e5c099313d1333f19388cac5736f2d",
        "1b989189209a4b1d3adc9d15966640f8dffefdd0727d275fa9b6c32a1c1731b4",
    },
    "containers/v1beta1/Api": {
        "b120e8ec3e91b7a54a14b8b8626b43fa7d5466b7e6b1dc6b48a9b773415b117e",
        "ac89f306677b2dea0e8ac3bcddd4c2127745e787836fcf53fdf3f54d11889c6c",
    },
    "data_orchestrator/v1alpha2/Api": {
        "d8c81af7e8394f3636ae6499db20ea9def791709d7b3d895b32c09919a1138d3",
        "a72c665a203dd5770a466d04d250d0a1060d7d32be421cc433efe832a94c3bab",
    },
    "datalab/v1beta1/Api": {"51bbac9568d28a7c7a9dde5d637a1245dd74dcd1f9602fdb4bed69099fbf516f"},
    "dataviz/v1alpha1/Api#experimental": {"138ac5ce26d3543c61a5001d8941c24ec41802cbbfc34a66ab338c6c726bca5b"},
    "datawarehouse/v1beta1/Api": {
        "cfb77159e67c3207ae9b6e5bd10605c90f9028c2b570d681b57f1d2d69ea718e",
        "087108ac55a4150b4479c60414de82b55735600e5a6794625b8b0fcf8894eb65",
    },
    "dedibox/v1/Api": {"023338b87307168291c5fa457048dd36902024464500f5dc02a9c96956bf29b2"},
    "dedibox/v1/BillingApi#experimental": {"15e6cf5532dc8e1110538f2fd42df9a9907ef87ea7ed53e3f4fcd22c171e1a5a"},
    "dedibox/v1/IPv6BlockApi#experimental": {"b7be67de8fa3bc0f693a2a6b7d51ac8778c2d4ee3650acc0d495cbb481f0e9b8"},
    "dedibox/v1/RpnApi#experimental": {"a4e2768038f7159063c7922497b6956c70025613bbc60d06e3ad9026ab8456e0"},
    "dedibox/v1/RpnSanApi#experimental": {"6fb3bf1212f8f7575903dfeef44cced08ff06b5346af2bb5935e1de9a540bfe2"},
    "dedibox/v1/RpnV1Api#experimental": {"3cfdc3d09a09865f5f38d68f7824b10a3dc4c6c9124c8eafb0390f3d34f4b840"},
    "dedibox/v1/RpnV2Api#experimental": {"ca1c6b7c87fea66f4abc87726014ae10a5a1b598bf7509e7337e7e1993febfdb"},
    "domain/v2beta1/Api": {"da6b3b3dc54e5090955c91dfcfd338c3c8882edc05e9a972b34fe119b85f21a3"},
    "domain/v2beta1/RegistrarApi": {
        "c97886a4ca3237e23b9de9bbbf3fff54d12b23efe4d0e173256b316c929c6217",
        "bb820c063029e90e0821972ac3001480cbf391b8731b320c642e64d5b1136a10",
    },
    "edge_services/v1beta1/Api": {
        "8c06e2c1ec7210fba9e7661b344adf4430bfec2f2a116d80eb9cdf779332027f",
        "942938744cbb8bb56ac58c29748e5b0d14ed14bf93d12d3efb41d715853b567a",
    },
    "edge_services/v1beta1/Api#experimental": {"757acc307ab17732814e7512486d542b5a155213fae50eb0d843152217c3db1d"},
    "environmental_footprint/v1alpha1/UserApi": {"c7c6635e5712b4e787e857d36323eebe3e91d0fc84fc5e6bffb33c02cbe3d086"},
    "file/v1alpha1/Api": {
        "0cfcde879282b59480030cb8f927e0d9f7eea1853332732a8b7b29a8a9854e0f",
        "dffe08c832138bcfd33706f4be07fc52b47f3412e26208e2bc7964936cb08e5a",
    },
    "flexible_ip/v1alpha1/Api": {
        "7fe4c63fb1b3c965ea44099d662da54e6c7ec23f024ec8fddfb2ac7f6bdad340",
        "811d7e894065636721b1037a8038b738a7f45f0e455a104a61531b9d143f0d92",
    },
    "functions/v1beta1/Api": {
        "81f4203b9a978a992e9eff4185c7691bb28e8cbab567a0408d4c7f7d63db0b56",
        "901b452733788731c2f11359a91adaa1c7680e1c4c7ddf8cbb9408d72a97523f",
    },
    "generative_apis/v1/Api": {"4b354b477e53310be1653e9b875584db05d08d86cf8c199abec1227911569574"},
    "iam/v1alpha1/Api": {
        "6d53f85d5fb57f3ac4e9966a5d2f3f84895149251d3d3326fa6d2c36b9610daa",
        "0ef56329b33774d0f705b4d1d940389c2a8351d30d21be770bb428efdb9ba38f",
    },
    "iam/v1alpha1/Api#experimental": {"e94e4fe7657788cbbcb16e982e78bba80222984d865a85e6ffd4e5e0e86288c4"},
    "inference/v1/Api": {
        "46f5c5a7b6566f47402a101cdfab99f64a99637558a500b6173cf24821d59896",
        "9112d6a4cdbb31ad5de897c0444547762da1d437964172a7efc453ad7bd9a054",
    },
    "instance/v1/Api": {
        "cc52f94d01516a345cfa2482c17e7dc5cab2d458cb4e2b06a43beb3106c9b8a8",
        "c74273dd172631548c0f575341ee4381a57830762ab481480c2bbd49570308d2",
    },
    "instance/v1/Api#experimental": {"8697eaad94e7f8f9260f758557ef22dd42781db2679f8f2a6bc76162095246f3"},
    "instance/v2alpha1/Api": {
        "5dd92a62af867b85dde5e6977d42ff06fc6575a0acd523ded35ba0ce639a78d1",
        "b7f8c463a3d9d9416091715081c74e6a7cc6d9e1e9fe60826013d16bc6f43d17",
    },
    "instance/v2alpha1/Api#experimental": {"da7643d22059a0547ba2c1029be778cc9755fe0d55e25f372a9aded5237178a7"},
    "instance/v2alpha1/VolumeApi": {
        "b48daaaa58267500f918108782db18e75ae04ca3efeff6d369cac1732dd0ee37",
        "43f263b6043310c99ec760c53a9c2b13a1b79be5ba8dd8bf00c1c0d872f0093b",
    },
    "interlink/v1beta1/Api": {
        "777dba5b1b5661be0888c54e7fc6e634d733f04cf614bbd2ed39fba7fbad0672",
        "a206272a26068602b2244c2e0410d71ddb2ebd4df4082e2430007e15df9e596b",
    },
    "iot/v1/Api": {
        "16a517a23145382a20ba1d04e982af9bfd8241cef16d7f64f78a944366d8deca",
        "8b1faf1f658b9b2f546ef82046ae2ab3f13bbb30a2e5351b23308a564596fcdd",
    },
    "ipam/v1/Api": {
        "db51191a639f0fe52cf2c8b9fb514625172ec12bfd526e19f343e640c6b5e2c4",
        "b95af2f0eb85ec41f43642f8fe659ef310bb2663d19956381f706ee011283b20",
    },
    "k8s/v1/Api": {
        "873ee1778eeaa9b2227530981dc89dbee8f8fde4bb129798bbbe9050e0b19fba",
        "1f6f78be6fc8eaae2172e19651f168fbfdf08268f01e6c9b3bc63ca10d81534c",
    },
    "kafka/v1alpha1/Api": {
        "4216a731eeacdb14882f76e745d9b590d65f727a70e1b95e07736dfe5388683b",
        "cbc7599bd8c8a74babe9132ea80ce8c441019f407662772e781f573afd55c1b0",
    },
    "key_manager/v1alpha1/Api": {
        "aa26c8d6c9c0159834389d681d518f1f83c3f24c2fdd2da62d0922d6ac88671e",
        "381057657dcdb7bf4dfa513dd901d645608bbc1be0f470a2a6493e47890949e9",
    },
    "lb/v1/ZonedApi": {
        "873439fe83b1bdcb6a2e13d11ddd7eb0544a05d77ea17da507e66226f9b469e4",
        "bd7d674931e2c1b755006aab3d72bc2aa7a505ff12cc528de9d27447fb138563",
    },
    "lb/v1/ZonedApi#experimental": {"20ad36ca639dd48cf3c06f2a025defc8230f9d49b75ad9e2385f7ced96d8e38a"},
    "mailbox/v1alpha1/Api": {"490c03fb8bca4e6b50dd51dbf6477a937de1a2aa4e8a90a61d75fd1d2ae4540d"},
    "marketplace/v2/Api": {"2a26f215eee406d2dd1699e2b7c36d66988f5fdea900b215c5702cd1fd85d4db"},
    "marketplace/v2/ConsoleApi": {"2d28e5bb2f301a75025ae6000599bd18d7f676d201b60c88bc13d43a8248b98c"},
    "messageq/v1alpha1/Api": {
        "f4b2dc51bf3d7c2f1a28d96f0210d6150fcff67fd546afd4dfb483d67779e2fd",
        "63244180d80432680f1d902366eb18ec7653c32811ea2f425c6b1cac395b37c6",
    },
    "mnq/v1beta1/ConsoleApi": {"916a76846c895469e420b69efd7370f736c41f1f461b3511e3d64df572991ff2"},
    "mnq/v1beta1/NatsApi": {"ccdd7cd0e9245f2b01b441f59c9a4967aa1cb618a5c88774a2f972b2dc077c57"},
    "mnq/v1beta1/SnsApi": {"fb3e341515ef0835413a9e912f202d32d1a36d5172956696aad17f6504d8dfa3"},
    "mnq/v1beta1/SqsApi": {"162ac398ee066c25939ebb51b5df36b38cb394d7cb3d253d3cdae722cc8fc060"},
    "mongodb/v1/Api": {
        "2410486abf6760fcd90293d6769c8da1359d921ed0081e63bfb5c82d8ddbf60e",
        "8f549612c4c4b744800635c5c3dc5c5b1e9f749938cfbe687cbe4c0e78853dc1",
    },
    "mongodb/v1alpha1/Api": {
        "27321d47d3d7c25f311dad790d7bbed36cb0057898dd14bdea0c2413d1158e6a",
        "3504d82273dea91312a24a1efbfb61b04d225adf608b76498f2daa08d9afe8db",
    },
    "partner/v1/Api": {"97a3ef83c48e1250e4fd31bfb78b83364e8faf7c7c9ab023d969aec892512547"},
    "product_catalog/v2alpha1/PublicCatalogApi": {"5f1849d97a338eefc8ac2ece41468969920fc46446cdbd2a35d5c24bc1e66fe1"},
    "qaas/v1alpha1/Api": {
        "6302bc360cf72ff33c52917c4e431fa32929db567d803d14d0bff5eae673b014",
        "bc8182e05c020b7d63d2f7e3581deec91da3ce6544ad8714ef8cb64cd71848ed",
    },
    "rdb/v1/Api": {
        "de2077674f4f477de71d46fccac7a0ec09c09b84d590ce24a91a4e2236e1905c",
        "f542a2c1978707df61f8aa3ff9b1efbbc5f10b216f0080f04c46d7f9710cc5da",
    },
    "redis/v1/Api": {
        "4d62434ee561e9f78260bce80b6b37fe3a4603b0555356d0c309097c753549a2",
        "d68c9eef0f0afe5581223055868c31778def627b3ab25910d851ac5c6fa95653",
    },
    "registry/v1/Api": {"d7f1a59915f8c1029f2fa001f6f25a3e272bdd2da977922fb2a25eff1f66c3ab"},
    "s2s_vpn/v1alpha1/Api": {
        "45a1a90c94ccda28944d562d2ca7d012d24f3bcf85095f4d4ff708dd59df97d1",
        "3404b8d4bae364bbaeba1ae9d5da93e186b20f23a7615c30434710662e5a4e61",
    },
    "search/v1alpha1/Api": {"f53db730f7db5dcf4d2094ece22b01471df875337f1222312b25e1f8f87ab210"},
    "searchdb/v1alpha1/Api": {
        "744103cf8fc0d7e2677b7de6c68f0a6d2069e192a30a9a375a0f26f56a10fe8c",
        "7cb850e6e2b66968da0567f8ae2b1cbf8296c177df9a0083bf47aa3425aa0c22",
    },
    "secret_manager/v1beta1/Api": {
        "f788cfabf19bf55eaceb48ddecaa7886062907ecfcacebd987af8ade1142f0ce",
        "8b2e910fc30740404a7aa2f428cf68468cf1537cf2fd8a9f81fef2be7ac0049f",
    },
    "secret_manager/v1beta1/Api#experimental": {"d8f17c328f81c4d44d3e598fd3b5997083ef56489d21b0cd28b13ef5f9d650ff"},
    "serverless_jobs/v1alpha1/Api": {
        "af2cbde4a586f69ccded715c4c1191508350ab3544a9f98a6cce8be25efa9326",
        "6ce6212fe91cbeaf6225567d6a703b5c44b12fdbebd88d6ad1a915b8f32a531b",
    },
    "serverless_jobs/v1alpha2/Api": {
        "0955ca2b3f28387d11005b302ab76ce0f81eb0f421556e60071962c5313daf24",
        "e5c570192746617a9a9bed84cb6a0535e9fe82d35630d493b5c64462b2eb9dfa",
    },
    "serverless_sqldb/v1alpha1/Api": {"e1ab341d36d60a3b85a5d250a23a3704f28c885e35ae41dc34279db3f6af9a4e"},
    "transactional_email/v1alpha1/Api": {"6dc5f711467e6b9a3dca06046511defdd7c6259daa99db544a40bd851abbbcbd"},
    "vpc/v2/Api": {
        "91162b5b0d307e5adaee2705b661c4bdc49a48e3499e421c95a8843e9b31750c",
        "d9b1e22bb1f1d6be3856f662f576852f0aef7b40a1335893ba633267c8013689",
    },
    "vpc/v2/Api#experimental": {"630b4cdcc7455d4e29cdd60bf1ec584fa21328d995a4fc36fba0bf2ccb265ebb"},
    "vpc/v2/RoutesWithNexthopApi#experimental": {"34b943856b22aa5dfb7897bcd846647079cee8bbcbe6520d54dcac624777c8ef"},
    "vpc_gw/v2/Api": {
        "8d1d89acc20d4be28a204185e6eb3daa4df82b8087b1711f1d3361b34b8bab38",
        "924b983855ae6bf6af324ec30437036ffbf958f32f3c63ccb268436b9e3d3832",
    },
    "vps/v1/VpsApi#experimental": {"9b80c1e5ea926cddfcffff4f845a9ca098cbdd3a078d253407fd3765821091cd"},
    "webhosting/v1/BackupApi": {"5b94e2038e1217e94254ebcff68989c67293ce749fe38c9a6abcc2bd60c4e4b0"},
    "webhosting/v1/ControlPanelApi#experimental": {"0fecfabf69b3a6cc09ecd45cc2e3dcc924968cd527096c994cd741d17940479d"},
    "webhosting/v1/DatabaseApi": {"67b5f78d3fa59933b541cc3ab4776eb77202cdc531c738555919d3305bea5f83"},
    "webhosting/v1/DnsApi": {"18f3888036506a02f08a282fc172e96799ee5de0ce809c75f4c191e07b1bb88f"},
    "webhosting/v1/FreeDomainApi": {"d3c4a34bd1065488fec966d18a7cb71a191638fb868be1de3e5c223633db7c04"},
    "webhosting/v1/FtpAccountApi": {"7d456c9b718a5fb6d80c5dd3c90d599ba7805c00e74db7ab0b617b9bbbb91ca9"},
    "webhosting/v1/HostingApi": {
        "fd5f275c7277c0b6bbc7aa83b6349a8fef15602dc1b46058578016d868cf8200",
        "d3d9dedbc8c98344d3e81e85c2eeb78a5fe193366579c893e73793dcc1b1e011",
    },
    "webhosting/v1/MailAccountApi": {"74d11433a65ec60e94b36b9771b7b0ee71f40f357fd5d992365f7675b2a53a35"},
    "webhosting/v1/OfferApi": {"76c5ce2bc996c452cc07418434eb529379f538d51a55120600a7e890563d5a40"},
    "webhosting/v1/WebsiteApi": {"4c90404db0d21c9d4d4bc49e137e13ba810aaa0d95431b4e64f9ed1ba14d5d52"},
}
