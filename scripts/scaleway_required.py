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
        "d8407d281bc7a872cc8429b655297988060ee48504a3b630b579006d38b8f5f2",
    },
    "apple_silicon/v1alpha1/PrivateNetworkApi": {
        "50c061004b16e4d3980b8009d4f69c80d0fc8df45b5b1b746b5e10de3f295550",
        "6b4b8df9a149a3f481591e33eb7ee5f74ebe1f477ade06962928601dee106f36",
    },
    "artifactregistry/v1alpha1/Api#experimental": {"0a7eafae2e4548ee530b991c1f1cf855a9fd851e9db1d42233bc2e6cd0c25054"},
    "audit_trail/v1alpha1/Api": {"c01da82a09087cf8f98efda02e81e55d25e342909f4d3539c1befcd9f57e3dd5"},
    "autoscaling/v1alpha2/Api": {
        "34e1b245434e4c7afb4b0fafb2aaf066cf3ee520d8613e31962c9504c5e24e09",
        "5411c0dc8ea93eda9d23353a155906439fe67730e82c8aa14b30b9bb0bd0e5f6",
    },
    "autoscaling/v1alpha2/Api#experimental": {"3d1c9717b69673b64719bcb539d9fe36b71cbc3d046bb7bb9a30ae1e1504a50f"},
    "baremetal/v1/Api": {
        "588c8f592401f8155e84fb66b50704d14c649735638f1601bfcb319e0e4ba502",
        "3135d99c02f52c92b1353edfaa82a1f651bbaf2bcdf1a46249722419ad209c7f",
    },
    "baremetal/v1/PrivateNetworkApi": {"db64d47efe80cb480c5f3b85afdd223e2054b604704ecfe324c4ad68994623dd"},
    "baremetal/v3/PrivateNetworkApi": {
        "a52da23010b49a9c32005984e5748522e53c0cc02d1aa3798cc62507c6552337",
        "404beed7e021b77eb3a3be69ce8ded7021714663ec58a6b65a3ac092b516870f",
    },
    "billing/v2/Api#experimental": {"400f069b61c6b8181beb595746f88696b573c84ddf2d410ac90d672c864c7ca4"},
    "billing/v2/ElectronicBillingApi#experimental": {
        "5659db5a7e29d5a92feb1b06d9cdfd3682bbf1b460210d940539787a3304510a",
    },
    "billing/v2beta1/Api": {"c6e936fe1c96988d04a1746f81d0a22cb768d12b022a2cfb623c6f8ebb5057d0"},
    "billing/v2beta1/FinOpsApi": {"880d7ff69d11bd4d06ea2bb1e9a2687b3423c65689a0c1f95784a0fbb08612ed"},
    "block/v1/Api": {
        "f643f4ae2c48427a4896cf87997f4f1a11d8a2aa878f7c7757527d96b3b1f740",
        "a8deb97a40d197801eefb0939d95031ae764fecf4e1407b77630322ec0451cc4",
    },
    "block/v1alpha1/Api": {
        "bb1221951e7ff2d2a1b7ade06aff25341a15b3d7545fad1b0884077f9ce39806",
        "8f9417966c4e240efb19e6df72629f8df889317376f963a1d965884c57339d28",
    },
    "cockpit/v1/GlobalApi": {"b1c0f21eb08102c39a2925df10dca8bd7345e6b6ab5f60967329b2ebf54ece0f"},
    "cockpit/v1/RegionalApi": {
        "e57455de178ce69605785d4f5273de7b9c94d8ab115603213c60940946ebb9c1",
        "41c496e3a1f83a6a33ac2ccdf3616bc99779a68a3e75e6fd90831a37761ca541",
    },
    "containers/v1/Api": {
        "dd54ec2ffbaa78819efccb6b034f2ebe94e5c099313d1333f19388cac5736f2d",
        "a94ecc4216450694fbbded482afa4f7ad78b12163e7c3d319e1eaaef077a448c",
    },
    "containers/v1beta1/Api": {
        "b120e8ec3e91b7a54a14b8b8626b43fa7d5466b7e6b1dc6b48a9b773415b117e",
        "8c3e3ec4e96a75fcd2f78cee293aa8e99c5b8a800bbf212c7cd659806c23b170",
    },
    "data_orchestrator/v1alpha2/Api": {
        "d8c81af7e8394f3636ae6499db20ea9def791709d7b3d895b32c09919a1138d3",
        "12af24a877b58c17add935ae737b542ac16a9e967baa04e9c1dcd57d62981018",
    },
    "datalab/v1beta1/Api": {"51bbac9568d28a7c7a9dde5d637a1245dd74dcd1f9602fdb4bed69099fbf516f"},
    "dataviz/v1alpha1/Api#experimental": {"3053c094359694de3e940e6d80c5e1588e04731b7e1365173aa6dac50cf3195f"},
    "datawarehouse/v1beta1/Api": {
        "cfb77159e67c3207ae9b6e5bd10605c90f9028c2b570d681b57f1d2d69ea718e",
        "abe0636626a0352a05d3c35465129d4a66d3849e60d928f6d134688da326fbd5",
    },
    "dedibox/v1/Api": {"023338b87307168291c5fa457048dd36902024464500f5dc02a9c96956bf29b2"},
    "dedibox/v1/BillingApi#experimental": {"19e982b24bcee7ff366d42de9397f5e869081407db023f41077031f2350f1579"},
    "dedibox/v1/IPv6BlockApi#experimental": {"0526fb873902c5ef9f037e73ebe16484a4e658fc3fdad17e6207c798f67ffbd0"},
    "dedibox/v1/RpnApi#experimental": {"97ca2673bd3243884a59df2bfd179099ea50b316da1c1a907e8f9faadde2123d"},
    "dedibox/v1/RpnSanApi#experimental": {"84fa6bbbac114e2080889538e3b5c64058b6c6bf1afa6678bb2e307aa1a8cf3b"},
    "dedibox/v1/RpnV1Api#experimental": {"bde8b3d01be4598ee321d7939f072d9c892abe70fc06e3e2b9508569779497e8"},
    "dedibox/v1/RpnV2Api#experimental": {"bd4962704e9614417ffb52b24470c0cc28668ecc004bc9cbcb55074d003e028e"},
    "domain/v2beta1/Api": {"da6b3b3dc54e5090955c91dfcfd338c3c8882edc05e9a972b34fe119b85f21a3"},
    "domain/v2beta1/RegistrarApi": {
        "c97886a4ca3237e23b9de9bbbf3fff54d12b23efe4d0e173256b316c929c6217",
        "74b512ff5c8dedc5fc1439abb82afc64677075dd6476cdc7f31c33b594d77efb",
    },
    "edge_services/v1beta1/Api": {
        "8c06e2c1ec7210fba9e7661b344adf4430bfec2f2a116d80eb9cdf779332027f",
        "168ec7c25baafac0a0669748cd500eb439f64b790d78d42e49f9971c31770a2e",
    },
    "edge_services/v1beta1/Api#experimental": {"33c39e1d4a2c14ab64d1d9cf72edc717946235f1ec907af5338d997e535c6ecc"},
    "environmental_footprint/v1alpha1/UserApi": {"c7c6635e5712b4e787e857d36323eebe3e91d0fc84fc5e6bffb33c02cbe3d086"},
    "file/v1alpha1/Api": {
        "0cfcde879282b59480030cb8f927e0d9f7eea1853332732a8b7b29a8a9854e0f",
        "a3689a7e6e377387edfab976f4b783ff311f7be41ffaa4bd1928bcda6d7d5327",
    },
    "flexible_ip/v1alpha1/Api": {
        "7fe4c63fb1b3c965ea44099d662da54e6c7ec23f024ec8fddfb2ac7f6bdad340",
        "2c196939f5bcdf12cb4a7007bf14938b37008e76844d36fd8470c68f146c7dd1",
    },
    "functions/v1beta1/Api": {
        "81f4203b9a978a992e9eff4185c7691bb28e8cbab567a0408d4c7f7d63db0b56",
        "39987ed19ec43ff6bda45838a9d21537532a7e8dccfcac4f018ed18eed7dfbc1",
    },
    "generative_apis/v1/Api": {"4b354b477e53310be1653e9b875584db05d08d86cf8c199abec1227911569574"},
    "iam/v1alpha1/Api": {
        "6d53f85d5fb57f3ac4e9966a5d2f3f84895149251d3d3326fa6d2c36b9610daa",
        "ff8655fb791a85bf296a6347f6834846bbbb01bc98c7968abfd6b2f3063bf947",
    },
    "iam/v1alpha1/Api#experimental": {"069b2d7214e504b2836d3975d57e2675c6f2f5e97b8778b842c4e09ef8a2ea29"},
    "inference/v1/Api": {
        "46f5c5a7b6566f47402a101cdfab99f64a99637558a500b6173cf24821d59896",
        "72c950794d8e0ffd38503a1fe83674be43b77879437909a23e8c2b0954456c2b",
    },
    "instance/v1/Api": {
        "cc52f94d01516a345cfa2482c17e7dc5cab2d458cb4e2b06a43beb3106c9b8a8",
        "2393d68440d88d3fdd719fcb7eaf724dc783f6dfdb1020d1123dfe3ccebf3ac9",
    },
    "instance/v1/Api#experimental": {"039a4c40657eb8b043bae2e0cfcb42b549bf1d7e3130b0e81d097608f6cb4316"},
    "instance/v2alpha1/Api": {
        "46bd5179e8c9f4f27bfe810dc97e5ff037b4e5435a0a977a81f58210c1d37901",
        "acf7c230b7add6687665dafa0d6bf4a4172a9047afcc5b73b61fed5a3fb3edfa",
    },
    "instance/v2alpha1/Api#experimental": {"40bf16bc998f61688b554989b61cbe7575f476721a514e60c9e6587c54ef9a68"},
    "instance/v2alpha1/VolumeApi": {
        "b48daaaa58267500f918108782db18e75ae04ca3efeff6d369cac1732dd0ee37",
        "a2af7cf2d068019f7c3fa1d508ca38f90323a2b5effed8f34c64b4351df8ddbe",
    },
    "interlink/v1beta1/Api": {
        "777dba5b1b5661be0888c54e7fc6e634d733f04cf614bbd2ed39fba7fbad0672",
        "aed87686d7ae556c327135e80de2a9d505cbfbada1607c80a507bb6992e0f8ee",
    },
    "iot/v1/Api": {
        "16a517a23145382a20ba1d04e982af9bfd8241cef16d7f64f78a944366d8deca",
        "f2e2932cdca20cb370d1863cd47aa28854e776dbcb47092e82cd0e2ecd493ca4",
    },
    "ipam/v1/Api": {
        "db51191a639f0fe52cf2c8b9fb514625172ec12bfd526e19f343e640c6b5e2c4",
        "424b98ccae5c403d643f7acbb7d024c2df8c30dc10e0fac0d062c66baf167f36",
    },
    "k8s/v1/Api": {
        "873ee1778eeaa9b2227530981dc89dbee8f8fde4bb129798bbbe9050e0b19fba",
        "f2e3c2a7e65197ad44475e9bb9fcd768a3e61962b7a9f4b9310eb532001c179b",
    },
    "kafka/v1alpha1/Api": {
        "4216a731eeacdb14882f76e745d9b590d65f727a70e1b95e07736dfe5388683b",
        "629f6c4dc36494521b3a4a0113192ec717f1079cbfdf2ea2790cba8c5b79bc3c",
    },
    "key_manager/v1alpha1/Api": {
        "aa26c8d6c9c0159834389d681d518f1f83c3f24c2fdd2da62d0922d6ac88671e",
        "97fdeca6929fd6d2ab62653dd485f33720f04d13e579ef734acdf806be41e31a",
    },
    "lb/v1/ZonedApi": {
        "873439fe83b1bdcb6a2e13d11ddd7eb0544a05d77ea17da507e66226f9b469e4",
        "6d74f5b3b2b6b725a4d4155bd7b76d7b2db8435ebefd6c7590adf8077ccbe5bc",
    },
    "lb/v1/ZonedApi#experimental": {"8df512def440065f4436d15e1b461a37e4f3df7f7fb62f59abbfb9c301895f0e"},
    "mailbox/v1alpha1/Api": {"490c03fb8bca4e6b50dd51dbf6477a937de1a2aa4e8a90a61d75fd1d2ae4540d"},
    "marketplace/v2/Api": {"2a26f215eee406d2dd1699e2b7c36d66988f5fdea900b215c5702cd1fd85d4db"},
    "marketplace/v2/ConsoleApi": {"2d28e5bb2f301a75025ae6000599bd18d7f676d201b60c88bc13d43a8248b98c"},
    "messageq/v1alpha1/Api": {
        "f4b2dc51bf3d7c2f1a28d96f0210d6150fcff67fd546afd4dfb483d67779e2fd",
        "9094c41370efd557c11207b57d04c7911d1ef386262f8f4dce957b77ce1683ec",
    },
    "mnq/v1beta1/ConsoleApi": {"916a76846c895469e420b69efd7370f736c41f1f461b3511e3d64df572991ff2"},
    "mnq/v1beta1/NatsApi": {"ccdd7cd0e9245f2b01b441f59c9a4967aa1cb618a5c88774a2f972b2dc077c57"},
    "mnq/v1beta1/SnsApi": {"fb3e341515ef0835413a9e912f202d32d1a36d5172956696aad17f6504d8dfa3"},
    "mnq/v1beta1/SqsApi": {"162ac398ee066c25939ebb51b5df36b38cb394d7cb3d253d3cdae722cc8fc060"},
    "mongodb/v1/Api": {
        "2410486abf6760fcd90293d6769c8da1359d921ed0081e63bfb5c82d8ddbf60e",
        "f7a7b2e87f5411696f9bc16056ff8d529b1ed2547f2b7ca33c858a0603b768d7",
    },
    "mongodb/v1alpha1/Api": {
        "27321d47d3d7c25f311dad790d7bbed36cb0057898dd14bdea0c2413d1158e6a",
        "980649a0577d65cc4a23b82f56bc0b31ef83f092111b7ce0141a16252bbb1534",
    },
    "partner/v1/Api": {"97a3ef83c48e1250e4fd31bfb78b83364e8faf7c7c9ab023d969aec892512547"},
    "product_catalog/v2alpha1/PublicCatalogApi": {"5f1849d97a338eefc8ac2ece41468969920fc46446cdbd2a35d5c24bc1e66fe1"},
    "qaas/v1alpha1/Api": {
        "6302bc360cf72ff33c52917c4e431fa32929db567d803d14d0bff5eae673b014",
        "06557fa10d7dc82ac2f4190048d3cfaaf8c21c8ddaa9a0534a99ad71e1590e9b",
    },
    "rdb/v1/Api": {
        "de2077674f4f477de71d46fccac7a0ec09c09b84d590ce24a91a4e2236e1905c",
        "e81a8b94736466f1d13f007946d7d46adb9a2147cc07915ff4cf8a5d761ea123",
    },
    "redis/v1/Api": {
        "4d62434ee561e9f78260bce80b6b37fe3a4603b0555356d0c309097c753549a2",
        "9a09df60a34e2d0122e184ba83fe6837d8305957d62d89de799eafac83ca4e5f",
    },
    "registry/v1/Api": {"d7f1a59915f8c1029f2fa001f6f25a3e272bdd2da977922fb2a25eff1f66c3ab"},
    "s2s_vpn/v1alpha1/Api": {
        "45a1a90c94ccda28944d562d2ca7d012d24f3bcf85095f4d4ff708dd59df97d1",
        "54aebf66db1879539202ecfbf1621ba25dc63aba82b48e4f78bc7d756e93b331",
    },
    "search/v1alpha1/Api": {"f53db730f7db5dcf4d2094ece22b01471df875337f1222312b25e1f8f87ab210"},
    "searchdb/v1alpha1/Api": {
        "744103cf8fc0d7e2677b7de6c68f0a6d2069e192a30a9a375a0f26f56a10fe8c",
        "7fdff107f6321c3afb6172fac6459efbe69f4237a485992017fe6472408b7143",
    },
    "secret_manager/v1beta1/Api": {
        "f788cfabf19bf55eaceb48ddecaa7886062907ecfcacebd987af8ade1142f0ce",
        "2fdcfebea73b8b2f80f8c306e2432fbbd3cfb1b75f365cf93850011551934fb3",
    },
    "secret_manager/v1beta1/Api#experimental": {"bead07f090352217bbf707dee15997d28ccde9f403a2b9485cc648b808063615"},
    "serverless_jobs/v1alpha1/Api": {
        "af2cbde4a586f69ccded715c4c1191508350ab3544a9f98a6cce8be25efa9326",
        "82eff8ed001c142cf1a468f3eb737b6ae771a9a162bfe1a951c50071b53f55cf",
    },
    "serverless_jobs/v1alpha2/Api": {
        "0955ca2b3f28387d11005b302ab76ce0f81eb0f421556e60071962c5313daf24",
        "878f2ae41e949638c8aaf92114d2138df850d7d3a6e161e70d835cd58f718733",
    },
    "serverless_sqldb/v1alpha1/Api": {"e1ab341d36d60a3b85a5d250a23a3704f28c885e35ae41dc34279db3f6af9a4e"},
    "transactional_email/v1alpha1/Api": {"6dc5f711467e6b9a3dca06046511defdd7c6259daa99db544a40bd851abbbcbd"},
    "vpc/v2/Api": {
        "91162b5b0d307e5adaee2705b661c4bdc49a48e3499e421c95a8843e9b31750c",
        "99cabc79febd6d2c0df0456a11293996e6c1386eef142e484ea1bfea275b21d6",
    },
    "vpc/v2/Api#experimental": {"a82618ec3106ba9eee459b57289361ea2bdfe75da14d99d93fbc1d3658d639b0"},
    "vpc/v2/RoutesWithNexthopApi#experimental": {"34b943856b22aa5dfb7897bcd846647079cee8bbcbe6520d54dcac624777c8ef"},
    "vpc_gw/v2/Api": {
        "8d1d89acc20d4be28a204185e6eb3daa4df82b8087b1711f1d3361b34b8bab38",
        "b898afa55be6f8dc3799a1ad038d5b93f65996a32545aea192c5e077d757fe27",
    },
    "vps/v1/VpsApi#experimental": {"ae435219757f6f5e303e7f56d2a96c9109d295a7238daaa73a06651cac19bd4e"},
    "webhosting/v1/BackupApi": {"5b94e2038e1217e94254ebcff68989c67293ce749fe38c9a6abcc2bd60c4e4b0"},
    "webhosting/v1/ControlPanelApi#experimental": {"0fecfabf69b3a6cc09ecd45cc2e3dcc924968cd527096c994cd741d17940479d"},
    "webhosting/v1/DatabaseApi": {"67b5f78d3fa59933b541cc3ab4776eb77202cdc531c738555919d3305bea5f83"},
    "webhosting/v1/DnsApi": {"18f3888036506a02f08a282fc172e96799ee5de0ce809c75f4c191e07b1bb88f"},
    "webhosting/v1/FreeDomainApi": {"d3c4a34bd1065488fec966d18a7cb71a191638fb868be1de3e5c223633db7c04"},
    "webhosting/v1/FtpAccountApi": {"7d456c9b718a5fb6d80c5dd3c90d599ba7805c00e74db7ab0b617b9bbbb91ca9"},
    "webhosting/v1/HostingApi": {
        "fd5f275c7277c0b6bbc7aa83b6349a8fef15602dc1b46058578016d868cf8200",
        "5710705006f75bc1c3d8d1036fedb30745bebce96d10cea14d720b995dd01b3c",
    },
    "webhosting/v1/MailAccountApi": {"74d11433a65ec60e94b36b9771b7b0ee71f40f357fd5d992365f7675b2a53a35"},
    "webhosting/v1/OfferApi": {"76c5ce2bc996c452cc07418434eb529379f538d51a55120600a7e890563d5a40"},
    "webhosting/v1/WebsiteApi": {"4c90404db0d21c9d4d4bc49e137e13ba810aaa0d95431b4e64f9ed1ba14d5d52"},
}
