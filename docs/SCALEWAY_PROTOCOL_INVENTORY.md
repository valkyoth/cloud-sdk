# Scaleway data-plane sources

Checkpoint 2, 2026-12-28. This is a source inventory, **not** a claim that
the SDK executes any of these operations. The
[control-plane allowance](SCALEWAY_SOURCE_INVENTORY.md) is not extended.

## Reproduce

```sh
python3 scripts/check_scaleway_protocols.py
python3 scripts/test-scaleway-protocols.py
python3 scripts/check_scaleway_protocols.py --fetch
python3 scripts/check_scaleway_protocols.py --capture /tmp/new-scaleway-protocols
```

The first two are offline CI checks. The third compares all **pinned** public
sources over HTTPS. The last creates a separate review candidate, never
overwriting an existing directory. Moving the document revision or a standards
revision requires reviewing the source list, changes to the compatibility
projection, and all affected wire implementations. No step fetches arbitrary
links in a document, executes MDX, follows redirects, or reads credentials.

[Inventory](../provider-drift/scaleway/protocols/inventory.json) records the
observation time, exact URLs, byte lengths, SHA-256 digests, and normalized rows.
There are 21 official product documents from
[Scaleway docs-content](https://github.com/scaleway/docs-content/tree/df311cdabe774a10d7d621c132aaf8df4dee892c)
and 10 separate upstream references. The stored compressed evidence is not
part of any published crate. Per-document line numbers and restriction digests
point back to the exact provider wording. Source URLs are literal constants,
not values taken from a lockfile. Source byte limits, deadlines, duplicate-key
rejection and content checks apply to offline reconstruction and live comparison
as appropriate. Pinned-source equality alone does not detect newer revisions.

## Compatibility decisions

| Product | Evidence and limits | Checkpoints |
| --- | --- | --- |
| [Object Storage](https://www.scaleway.com/en/docs/object-storage/api-clients/s3-api-support/) | 57 supported S3 actions, two deprecated lifecycle calls and two notification calls in development. Use the supported replacements only. The table's GetService, CreateMultipart and ListMultipart map to ListBuckets, CreateMultipartUpload and ListMultipartUploads; browser OPTIONS and POST are not ordinary AWS SDK operations. | 23-27 |
| [Queues](https://www.scaleway.com/en/docs/queues/reference-content/queues-support/) | 14 SQS actions, 60 request/response rows and 31 attribute rows. Queue credentials sign for SQS, not SNS. Receiving changes visibility. | 54-55 |
| [Topics](https://www.scaleway.com/en/docs/topics-and-events/reference-content/topics-and-events-support/) | 14 SNS actions, 51 request/response rows and 18 attribute rows. Confirmation is not permission to follow a subscription URL. | 54, 56 |
| [Container Registry](https://www.scaleway.com/en/docs/container-registry/how-to/connect-docker-cli/) | Docker login, push and pull. The OCI distribution 1.1.1 table is a wire reference; optional tag/catalog, registry DELETE, mount, referrers, upload-status and monolithic variants have no independent provider support claim here. Use the provider's control API for image/tag management. The pull guide specifies 20 pulls/min per image. | 28-29 |
| [Cockpit](https://www.scaleway.com/en/docs/cockpit/reference-content/cockpit-supported-endpoints/) | 84 listed method/path pairs for metrics, logs, traces and alert manager. A wildcard is an upstream route family, not a caller-controlled suffix. Intersect it with the relevant Mimir, Loki, Tempo, Prometheus, Alertmanager or OTLP contract. Writes require a custom source where specified. Federation is not assumed to be free. | 64-66 |
| [Generative APIs](https://www.scaleway.com/en/developers/api/generative-apis) | 11 operations shared with the OpenAPI snapshot, not counted twice. Public model discovery, project calls and dedicated deployment URLs have separate scopes. The legacy completions endpoint is explicitly unsupported. Batch, audio, streaming, limits and authorization are not inferred from OpenAI compatibility alone. | 71-74 |

All 14 listed SQS actions and 13 SNS actions have independently replayed
fixtures. The SNS table marks `AttributeName` partial for
`SetSubscriptionAttributes` but marks all five subscription attributes
unsupported. No safe request can be constructed for that action. The
[coverage gate](SCALEWAY_COVERAGE.md) requires re-review if the exact set
or any support status changes. Do not retry with unrestricted AWS settings.

The AWS model dates are S3 2006-03-01, SQS 2012-11-05 and SNS 2010-03-31.
They describe wire shapes, **not** all supported options. Y/N/P preserves
Scaleway's full/no/partial distinction; a partial row is not a blanket grant.
The SQS provider table uses Query-style names even where modern SDKs use
JSON. Model identity is not evidence that every protocol variant works.
The provider lists each Cockpit method group more broadly than individual
upstreams; unmatched combinations cannot become executable by inference.

The Audit Trail endpoint list describes tracked actions, not a second callable
API. Native application protocols, browser operations, and workloads running on
customer endpoints are outside this HTTP inventory. Any additional documented
provider surface found during refresh requires an owner before qualification.
