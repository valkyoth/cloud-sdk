# Scaleway Accounts, Annotations And Search

Enable [typed control operations](SCALEWAY_CONTROL.md). These global
interfaces require an explicit organization. The credentials themselves
do not establish the intended scope.

| Module under `control` | Covered operations | Additional checks |
| --- | --- | --- |
| `account::v3::project` | List, get, create, update, set qualification, delete, delete with resources | Organization and project binding; separate cascade confirmation |
| `account::v3::contract` | List, check, create, validate, download | Sensitive reads and independent acceptance of legal terms |
| `annotations::v1::api` | Key/value lists and CRUD, combined list, binding list/create/delete | Target SRN, value, key and returned identifier checks |
| `search::v1alpha1::api` | Resource search | Explicit query, organization, repeated filter fields and page token |

Use an organization-only scope for project creation. For project reads or
changes by ID supply both organization and project. A project-scoped list
or search must explicitly include that same project filter. Search is an
alpha API: do not infer that a result transfers ownership, permission, or
an authority for sending credentials to an extracted resource location.

```rust
use cloud_sdk_scaleway::control::{ContractError, search::v1alpha1::api::SearchResources};

let organization = "22222222-2222-4222-8222-222222222222";
let project = "11111111-1111-4111-8111-111111111111";
let selection = [project];
let request = SearchResources::request("example", organization)?
    .with(SearchResources::PROJECT_IDS, &selection)?
    .with(SearchResources::PAGE_SIZE, 10)?;
assert_eq!(format!("{request:?}"), "Record([redacted])");
# Ok::<(), ContractError>(())
```

## Destructive operations

The [ordinary project deletion workflow](https://www.scaleway.com/en/docs/organizations-and-projects/how-to/delete-a-project/)
and the API's cascading removal are different operations. Before either,
independently confirm the expected project and organization, status
`active`, applicable protection and outstanding resource inventory. Never
mark remote preconditions as satisfied for a protected, deleting, unknown
or mismatched project. No local check locks the provider against changes
after that observation.

The SDK rejects the default project (project ID equals organization ID)
and treats the absence of a removal decision as denial. Use
`ProjectRemoval::Empty` only after confirming the inventory is empty.
`ProjectRemoval::WithResources` requires the independently observed name
and project ID, and authorizes neither a different target nor ordinary
deletion. Both require a separate destructive approval and validity
window. Never retry an uncertain delete automatically.

## Contracts and private data

Confirm applicable terms and cost exposure independently. The
`accept_contract()` acknowledgement is required to create or validate a
signature, including creation with `validated: false`. It does not replace
approval. A validated-but-never-created response is invalid. Inspect
protected outputs via callbacks and keep downloaded bytes confidential.
An optional signature SRN has the global form
`srn://account.scw.eu/contract-signatures/{id}`; its ID must agree with the
signature, including on list responses. It is not a project or a contract ID.
Responses lacking an echoed identity rely on the authenticated exchange;
they are not independent ownership evidence.

Account recovery, web login, signup and other [unlisted-only routes](SCALEWAY_SCOPE_RESEARCH.md)
are not callable. No console cookie, session or recovery credential is
requested. The public protocol references and their exact source hashes
are tracked in the [source inventory](SCALEWAY_SOURCE_INVENTORY.md).
