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
        "edd25b62680a35db1da18054b16e0190aaa1ba181e12cc297087990543d974eb",
    },
    "apple_silicon/v1alpha1/PrivateNetworkApi": {
        "50c061004b16e4d3980b8009d4f69c80d0fc8df45b5b1b746b5e10de3f295550",
        "a080d0e77c232f43089cb19cbe3c25463c0c7e8f833c65b563682183158dec9d",
    },
    "artifactregistry/v1alpha1/Api#experimental": {"629938d2ed98fd91f84897264104cfabdcd4b3a6b85f514c2477d42eebf7bfd9"},
    "audit_trail/v1alpha1/Api": {"c01da82a09087cf8f98efda02e81e55d25e342909f4d3539c1befcd9f57e3dd5"},
    "autoscaling/v1alpha2/Api": {
        "34e1b245434e4c7afb4b0fafb2aaf066cf3ee520d8613e31962c9504c5e24e09",
        "e8dd8714d8ac35b40645562a849f253e6658839897bd1ef75f62b16b596cfcca",
    },
    "autoscaling/v1alpha2/Api#experimental": {"72f76d5e9075b64be92c660485a580c1b55bb4ec135c96f5c17ea5caf2c832e0"},
    "baremetal/v1/Api": {
        "588c8f592401f8155e84fb66b50704d14c649735638f1601bfcb319e0e4ba502",
        "87640dc07f0f3bbb87ddbc89eb34b60dc8e4fe8ef27ec6e7e4d31250e53d3c20",
    },
    "baremetal/v1/PrivateNetworkApi": {"db64d47efe80cb480c5f3b85afdd223e2054b604704ecfe324c4ad68994623dd"},
    "baremetal/v3/PrivateNetworkApi": {
        "a52da23010b49a9c32005984e5748522e53c0cc02d1aa3798cc62507c6552337",
        "191f676124097a039288a5cdc0bd5540d94c4f13c202b6dff64667443733c5dd",
    },
    "billing/v2/Api#experimental": {"18fff4e229d97141c6bd8f513981bf572acba77553e0d30347e25caa151a86b0"},
    "billing/v2/ElectronicBillingApi#experimental": {
        "c8cbcf85dc1608f057e48db36587a7b87e856bac587604f6b32534e23b31eaa9",
    },
    "billing/v2beta1/Api": {"c6e936fe1c96988d04a1746f81d0a22cb768d12b022a2cfb623c6f8ebb5057d0"},
    "billing/v2beta1/FinOpsApi": {"880d7ff69d11bd4d06ea2bb1e9a2687b3423c65689a0c1f95784a0fbb08612ed"},
    "block/v1/Api": {
        "f643f4ae2c48427a4896cf87997f4f1a11d8a2aa878f7c7757527d96b3b1f740",
        "e63e4082b7750c69c12a97864ca24cad97c1f4d0772ee727d9e03bf77dbe922c",
    },
    "block/v1alpha1/Api": {
        "bb1221951e7ff2d2a1b7ade06aff25341a15b3d7545fad1b0884077f9ce39806",
        "76e0a9f4a27f3207a6ea348ca1c83f4d28c4b4d5ed642ebe03e28513dc0eb029",
    },
    "cockpit/v1/GlobalApi": {"b1c0f21eb08102c39a2925df10dca8bd7345e6b6ab5f60967329b2ebf54ece0f"},
    "cockpit/v1/RegionalApi": {
        "e57455de178ce69605785d4f5273de7b9c94d8ab115603213c60940946ebb9c1",
        "25660bb80101a9afe40a947c8be56f218801a5c7567d3101f2346039dbac641c",
    },
    "containers/v1/Api": {
        "dd54ec2ffbaa78819efccb6b034f2ebe94e5c099313d1333f19388cac5736f2d",
        "d129119d71b3df52ee63d5f89f9f385aea3953cfb826175660fcb264fb3297dd",
    },
    "containers/v1beta1/Api": {
        "b120e8ec3e91b7a54a14b8b8626b43fa7d5466b7e6b1dc6b48a9b773415b117e",
        "7b4cfe9c41bc2c19b2f689805ff30c466034d40c13b0467cfdf50c3bc5b43647",
    },
    "data_orchestrator/v1alpha2/Api": {
        "d8c81af7e8394f3636ae6499db20ea9def791709d7b3d895b32c09919a1138d3",
        "6018b63039e105eda872a447babf0bfe23de72d8e26abf1c1a1c465b5866b19f",
    },
    "datalab/v1beta1/Api": {"51bbac9568d28a7c7a9dde5d637a1245dd74dcd1f9602fdb4bed69099fbf516f"},
    "dataviz/v1alpha1/Api#experimental": {"c02403dff8e598399fd5040878d70cb1322bd056c27e4da84593ed50379f3909"},
    "datawarehouse/v1beta1/Api": {
        "cfb77159e67c3207ae9b6e5bd10605c90f9028c2b570d681b57f1d2d69ea718e",
        "52a97983b186bcde85fc6e3dd06517d119d4181bb4717c8273ad855614e69138",
    },
    "dedibox/v1/Api": {"023338b87307168291c5fa457048dd36902024464500f5dc02a9c96956bf29b2"},
    "dedibox/v1/BillingApi#experimental": {"10b7f3823cd289290b9631b2e16b8063eb8b3c95b3a85b23f9e8a9c2e7dfbc20"},
    "dedibox/v1/IPv6BlockApi#experimental": {"ede16cb49de20b22b9c09946640aae586464d975e2e6663d7fb43fb2cfbc3ed8"},
    "dedibox/v1/RpnApi#experimental": {"c8bf290739c41b7f94f9088cb646712afdc5a81fd93be1c05ecb50fc59fab6b7"},
    "dedibox/v1/RpnSanApi#experimental": {"0430f847c61fd1675fe8da09684afa131c7d59ac0cb7e87a22120a531f847935"},
    "dedibox/v1/RpnV1Api#experimental": {"e949f57a1e483be86d4222e327df45e62454a0a7d54e78581ba5773e7cb97a5c"},
    "dedibox/v1/RpnV2Api#experimental": {"eec27c4af5672a5e81cf79a063d8b74d58ebc23a00c002ab91b74e5de5851c68"},
    "domain/v2beta1/Api": {"da6b3b3dc54e5090955c91dfcfd338c3c8882edc05e9a972b34fe119b85f21a3"},
    "domain/v2beta1/RegistrarApi": {
        "c97886a4ca3237e23b9de9bbbf3fff54d12b23efe4d0e173256b316c929c6217",
        "48843fd3972648bae09a96c3cec4383da176a4caca2482aebc4ecfabd1aa8288",
    },
    "edge_services/v1beta1/Api": {
        "8c06e2c1ec7210fba9e7661b344adf4430bfec2f2a116d80eb9cdf779332027f",
        "b56a5b48804c6a16aebdfb0c9e0bf9f4101a9ddb79219ba2810a75fc94e5f842",
    },
    "edge_services/v1beta1/Api#experimental": {"446b0fd6ad008dd9ca147d9ef320e79ab1747b764ace058a31dbe6ae49a30291"},
    "environmental_footprint/v1alpha1/UserApi": {"c7c6635e5712b4e787e857d36323eebe3e91d0fc84fc5e6bffb33c02cbe3d086"},
    "file/v1alpha1/Api": {
        "0cfcde879282b59480030cb8f927e0d9f7eea1853332732a8b7b29a8a9854e0f",
        "8635c8446b906bfbb9c0d2d9a52597907a61e3506d22ac01ed621e898f529cc7",
    },
    "flexible_ip/v1alpha1/Api": {
        "7fe4c63fb1b3c965ea44099d662da54e6c7ec23f024ec8fddfb2ac7f6bdad340",
        "0a444fa900638c97a57a011fc72dee985e4ddd81bc9c8acfe4c75d3ae0c60e50",
    },
    "functions/v1beta1/Api": {
        "81f4203b9a978a992e9eff4185c7691bb28e8cbab567a0408d4c7f7d63db0b56",
        "457b32518d35b8523bef617f2486f7f039fabcc9afc1fbd00e0aad6f09f9acfc",
    },
    "generative_apis/v1/Api": {"4b354b477e53310be1653e9b875584db05d08d86cf8c199abec1227911569574"},
    "iam/v1alpha1/Api": {
        "6d53f85d5fb57f3ac4e9966a5d2f3f84895149251d3d3326fa6d2c36b9610daa",
        "6d11a4059208e082f8c0e68a9562beba06a3e20110a9dc29b091b9559afbdf40",
    },
    "iam/v1alpha1/Api#experimental": {"1f2b505eb0054832c2474a803ff433d3a5f2641b30064ef113c8c47e0142cdde"},
    "inference/v1/Api": {
        "46f5c5a7b6566f47402a101cdfab99f64a99637558a500b6173cf24821d59896",
        "694eb1ef3d25ac0be9f8e30427034fa014283c4418be8a726386922aefd81831",
    },
    "instance/v1/Api": {
        "cc52f94d01516a345cfa2482c17e7dc5cab2d458cb4e2b06a43beb3106c9b8a8",
        "cebd0e5d608e0ebdf80a583903eb57ec0c79ac7dd741fe8276f48db86f20abc4",
    },
    "instance/v1/Api#experimental": {"77e1ff8b93c5bf327c40d5652207709115f424d1e4b809b8b852a5623d38e73f"},
    "instance/v2alpha1/Api": {
        "5dd92a62af867b85dde5e6977d42ff06fc6575a0acd523ded35ba0ce639a78d1",
        "89826150553bda1719a2151ba6795070eb2227a2f29ddbd5993403b4021ecdc7",
    },
    "instance/v2alpha1/Api#experimental": {"4e1ecfa2d4b377751ed3dbe6ab0b65d452769f4bd6dacf8d67f0786e63b98c38"},
    "instance/v2alpha1/VolumeApi": {
        "b48daaaa58267500f918108782db18e75ae04ca3efeff6d369cac1732dd0ee37",
        "f32161c5bbe61ed94f5380dfe4fcb122c6cbde79110d342fb1f5007905bd8077",
    },
    "interlink/v1beta1/Api": {
        "777dba5b1b5661be0888c54e7fc6e634d733f04cf614bbd2ed39fba7fbad0672",
        "ad1d202f3771e893513c28969c48e8c5c08af5c2bd287cb61244f6d94f2116c9",
    },
    "iot/v1/Api": {
        "16a517a23145382a20ba1d04e982af9bfd8241cef16d7f64f78a944366d8deca",
        "1077518a8dc27a5e44e29c6f7bb6992210dfe42d71800c86cba642fb1796fb15",
    },
    "ipam/v1/Api": {
        "db51191a639f0fe52cf2c8b9fb514625172ec12bfd526e19f343e640c6b5e2c4",
        "4fafb545e583389992351768fa34d33464b48959732be2b19397bf2f15208543",
    },
    "k8s/v1/Api": {
        "873ee1778eeaa9b2227530981dc89dbee8f8fde4bb129798bbbe9050e0b19fba",
        "1e669d7b412e508f05f1fd6e46b019ae97f162b0bca49955b8a4923a8906cd88",
    },
    "kafka/v1alpha1/Api": {
        "4216a731eeacdb14882f76e745d9b590d65f727a70e1b95e07736dfe5388683b",
        "889ce7ddc82a4d6c5efb3953117daff46530047d7d2f8f4ba7668d411b430060",
    },
    "key_manager/v1alpha1/Api": {
        "aa26c8d6c9c0159834389d681d518f1f83c3f24c2fdd2da62d0922d6ac88671e",
        "56d3834f3f21453b0d1dbeb9c31c81849cf8f08fd3d7f63370645add109667d9",
    },
    "lb/v1/ZonedApi": {
        "873439fe83b1bdcb6a2e13d11ddd7eb0544a05d77ea17da507e66226f9b469e4",
        "25f8244bbd563b49c8f8afc3327632f296da9268afd30eab2342ef39a6ad8100",
    },
    "lb/v1/ZonedApi#experimental": {"5f3b9fe1111ebf445f22c6ef373e7d29e75cefdb4bc6cca3d181715f8a5954e1"},
    "mailbox/v1alpha1/Api": {"490c03fb8bca4e6b50dd51dbf6477a937de1a2aa4e8a90a61d75fd1d2ae4540d"},
    "marketplace/v2/Api": {"2a26f215eee406d2dd1699e2b7c36d66988f5fdea900b215c5702cd1fd85d4db"},
    "marketplace/v2/ConsoleApi": {"2d28e5bb2f301a75025ae6000599bd18d7f676d201b60c88bc13d43a8248b98c"},
    "messageq/v1alpha1/Api": {
        "f4b2dc51bf3d7c2f1a28d96f0210d6150fcff67fd546afd4dfb483d67779e2fd",
        "88f8f3bef4c71ae35541200c363e0559291b17431a28861a7885fc13baa01011",
    },
    "mnq/v1beta1/ConsoleApi": {"916a76846c895469e420b69efd7370f736c41f1f461b3511e3d64df572991ff2"},
    "mnq/v1beta1/NatsApi": {"ccdd7cd0e9245f2b01b441f59c9a4967aa1cb618a5c88774a2f972b2dc077c57"},
    "mnq/v1beta1/SnsApi": {"fb3e341515ef0835413a9e912f202d32d1a36d5172956696aad17f6504d8dfa3"},
    "mnq/v1beta1/SqsApi": {"162ac398ee066c25939ebb51b5df36b38cb394d7cb3d253d3cdae722cc8fc060"},
    "mongodb/v1/Api": {
        "2410486abf6760fcd90293d6769c8da1359d921ed0081e63bfb5c82d8ddbf60e",
        "3b2f2dd80d388e3faee45c56dbac9ba60e45232c8707b1621755f9845d3c6ab6",
    },
    "mongodb/v1alpha1/Api": {
        "27321d47d3d7c25f311dad790d7bbed36cb0057898dd14bdea0c2413d1158e6a",
        "7cc9e7d0ffc8bdece4512d15abbcd7cb1a357357e1f22ff38e5bd2f4755f2c5d",
    },
    "partner/v1/Api": {"97a3ef83c48e1250e4fd31bfb78b83364e8faf7c7c9ab023d969aec892512547"},
    "product_catalog/v2alpha1/PublicCatalogApi": {"5f1849d97a338eefc8ac2ece41468969920fc46446cdbd2a35d5c24bc1e66fe1"},
    "qaas/v1alpha1/Api": {
        "6302bc360cf72ff33c52917c4e431fa32929db567d803d14d0bff5eae673b014",
        "e50bdb08517f41bd5f8e7f5880d9dfac6f48925d02cae507fde7320f55dea9af",
    },
    "rdb/v1/Api": {
        "de2077674f4f477de71d46fccac7a0ec09c09b84d590ce24a91a4e2236e1905c",
        "6405603dd4d7697effa1dcb63a98a4d37ac68bd878f5b7663ab3bafa1438daac",
    },
    "redis/v1/Api": {
        "4d62434ee561e9f78260bce80b6b37fe3a4603b0555356d0c309097c753549a2",
        "f09f8fdc16bb40a79db2113d5fbb4da436dba62df44bd7a359858980060d1acb",
    },
    "registry/v1/Api": {"d7f1a59915f8c1029f2fa001f6f25a3e272bdd2da977922fb2a25eff1f66c3ab"},
    "s2s_vpn/v1alpha1/Api": {
        "45a1a90c94ccda28944d562d2ca7d012d24f3bcf85095f4d4ff708dd59df97d1",
        "79c8c2afb904225c91b2ac49912360b8a9071ebdf285e19cafff3e6da59c9122",
    },
    "search/v1alpha1/Api": {"f53db730f7db5dcf4d2094ece22b01471df875337f1222312b25e1f8f87ab210"},
    "searchdb/v1alpha1/Api": {
        "744103cf8fc0d7e2677b7de6c68f0a6d2069e192a30a9a375a0f26f56a10fe8c",
        "8949e7623319738eb221924e8e53e43aa8cff5efa324259d2bd8a986ba687b7b",
    },
    "secret_manager/v1beta1/Api": {
        "f788cfabf19bf55eaceb48ddecaa7886062907ecfcacebd987af8ade1142f0ce",
        "d350936565ffb22a6b7d4fc8a09574fccb5a7441a3e250c3b79b5e8f12886aa9",
    },
    "secret_manager/v1beta1/Api#experimental": {"75ca5c1435bc1ef029a643ec18c3a76e046e88f8a649fce80ce30c623455c6b7"},
    "serverless_jobs/v1alpha1/Api": {
        "af2cbde4a586f69ccded715c4c1191508350ab3544a9f98a6cce8be25efa9326",
        "a93f35e314a72318385f8d4014827ed5fc8d5e1e1133110c0756b814de957071",
    },
    "serverless_jobs/v1alpha2/Api": {
        "0955ca2b3f28387d11005b302ab76ce0f81eb0f421556e60071962c5313daf24",
        "0d5097e508108a33d5a474cc06dac80d5a6b9ce9e72ab2f3b44ebf6f6d76ebe8",
    },
    "serverless_sqldb/v1alpha1/Api": {"e1ab341d36d60a3b85a5d250a23a3704f28c885e35ae41dc34279db3f6af9a4e"},
    "transactional_email/v1alpha1/Api": {"6dc5f711467e6b9a3dca06046511defdd7c6259daa99db544a40bd851abbbcbd"},
    "vpc/v2/Api": {
        "91162b5b0d307e5adaee2705b661c4bdc49a48e3499e421c95a8843e9b31750c",
        "a296e070c896860c1f0654eff74ce575cd12bfb63b912497275b7778d4bf0f29",
    },
    "vpc/v2/Api#experimental": {"7a78a2b696cf6bbe6ae29c4ccf86c1aceb31653c910924a1f1ca3473cce4954b"},
    "vpc/v2/RoutesWithNexthopApi#experimental": {"34b943856b22aa5dfb7897bcd846647079cee8bbcbe6520d54dcac624777c8ef"},
    "vpc_gw/v2/Api": {
        "8d1d89acc20d4be28a204185e6eb3daa4df82b8087b1711f1d3361b34b8bab38",
        "620b754035c6fab19a6bbc61f6e371ca4674d226edd056882b1e5ea7ead9488a",
    },
    "vps/v1/VpsApi#experimental": {"1589dc6736f0fc2b1768605262d4664f868d8d973f60ec438cbfbb94c95ef254"},
    "webhosting/v1/BackupApi": {"5b94e2038e1217e94254ebcff68989c67293ce749fe38c9a6abcc2bd60c4e4b0"},
    "webhosting/v1/ControlPanelApi#experimental": {"0fecfabf69b3a6cc09ecd45cc2e3dcc924968cd527096c994cd741d17940479d"},
    "webhosting/v1/DatabaseApi": {"67b5f78d3fa59933b541cc3ab4776eb77202cdc531c738555919d3305bea5f83"},
    "webhosting/v1/DnsApi": {"18f3888036506a02f08a282fc172e96799ee5de0ce809c75f4c191e07b1bb88f"},
    "webhosting/v1/FreeDomainApi": {"d3c4a34bd1065488fec966d18a7cb71a191638fb868be1de3e5c223633db7c04"},
    "webhosting/v1/FtpAccountApi": {"7d456c9b718a5fb6d80c5dd3c90d599ba7805c00e74db7ab0b617b9bbbb91ca9"},
    "webhosting/v1/HostingApi": {
        "fd5f275c7277c0b6bbc7aa83b6349a8fef15602dc1b46058578016d868cf8200",
        "953501d733136ec56e5cc90485adcd1030a57277f34abad1aeb0438ce00cf242",
    },
    "webhosting/v1/MailAccountApi": {"74d11433a65ec60e94b36b9771b7b0ee71f40f357fd5d992365f7675b2a53a35"},
    "webhosting/v1/OfferApi": {"76c5ce2bc996c452cc07418434eb529379f538d51a55120600a7e890563d5a40"},
    "webhosting/v1/WebsiteApi": {"4c90404db0d21c9d4d4bc49e137e13ba810aaa0d95431b4e64f9ed1ba14d5d52"},
}
