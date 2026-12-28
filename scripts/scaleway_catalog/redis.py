"""C48: reviewed Redis v1 request fields beyond the generated schema."""

# A paid order must specify the number of nodes. Selecting 1, 2 or 3..6
# also determines topology and the minimum static endpoint address count.
# Keep optional TLS and endpoint fields optional on the wire: potential
# plaintext and default public exposure require explicit runtime approval.
REQUIRED: dict[str, str] = {
    "redis/v1/Api/CreateCluster": "cluster_size",
}
