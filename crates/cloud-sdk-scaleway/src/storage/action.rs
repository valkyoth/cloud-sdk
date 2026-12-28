use cloud_sdk::Method;

use super::{Error, Result};

macro_rules! actions {
    ($($id:ident, $alias:literal, $method:ident, $uri:literal, $owner:literal, $operation:literal;)+) => {
        /// Closed set of supported actions, using standard operation names.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[non_exhaustive]
        pub enum Action {
            $(
                #[doc = concat!($alias, " (", stringify!($method), " ", $uri, ").")]
                $id,
            )+
        }

        impl Action {
            /// All and only the supported rows in the pinned compatibility table.
            pub const ALL: &'static [Self] = &[$(Self::$id,)+];

            /// Exact, case-sensitive inventory name.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$id => $alias,)+ }
            }

            /// Standard operation identifier for model lookup.
            #[must_use]
            pub const fn standard(self) -> &'static str {
                match self { $(Self::$id => stringify!($id),)+ }
            }

            /// Wire method for this action.
            #[must_use]
            pub const fn method(self) -> Method {
                match self { $(Self::$id => Method::$method,)+ }
            }

            /// Path-style model URI, before binding the address and query parameters.
            #[must_use]
            pub const fn template(self) -> &'static str {
                match self { $(Self::$id => $uri,)+ }
            }

            /// Delivery checkpoint that owns this action.
            #[must_use]
            pub const fn checkpoint(self) -> u8 {
                match self { $(Self::$id => $owner,)+ }
            }

            pub(super) const fn operation(self) -> &'static str {
                match self { $(Self::$id => $operation,)+ }
            }
        }
    };
}

// Audited by scripts/scaleway_s3_inventory.py. A model entry alone grants no access.
actions! {
    ListBuckets, "GetService", Get, "/", 24, "list_buckets";
    CreateBucket, "CreateBucket", Put, "/{Bucket}", 24, "create_bucket";
    DeleteBucket, "DeleteBucket", Delete, "/{Bucket}", 24, "delete_bucket";
    DeleteBucketCors, "DeleteBucketCors", Delete, "/{Bucket}?cors", 24, "delete_bucket_cors";
    DeleteBucketEncryption, "DeleteBucketEncryption", Delete, "/{Bucket}?encryption", 27, "delete_bucket_encryption";
    DeleteBucketLifecycle, "DeleteBucketLifecycle", Delete, "/{Bucket}?lifecycle", 24, "delete_bucket_lifecycle";
    DeleteBucketPolicy, "DeleteBucketPolicy", Delete, "/{Bucket}?policy", 27, "delete_bucket_policy";
    DeleteBucketTagging, "DeleteBucketTagging", Delete, "/{Bucket}?tagging", 24, "delete_bucket_tagging";
    DeleteBucketWebsite, "DeleteBucketWebsite", Delete, "/{Bucket}?website", 27, "delete_bucket_website";
    GetBucketAcl, "GetBucketAcl", Get, "/{Bucket}?acl", 27, "get_bucket_acl";
    GetBucketCors, "GetBucketCors", Get, "/{Bucket}?cors", 24, "get_bucket_cors";
    GetBucketEncryption, "GetBucketEncryption", Get, "/{Bucket}?encryption", 27, "get_bucket_encryption";
    GetBucketLifecycleConfiguration, "GetBucketLifecycleConfiguration", Get, "/{Bucket}?lifecycle", 24, "get_bucket_lifecycle_configuration";
    GetBucketLocation, "GetBucketLocation", Get, "/{Bucket}?location", 24, "get_bucket_location";
    GetBucketPolicy, "GetBucketPolicy", Get, "/{Bucket}?policy", 27, "get_bucket_policy";
    GetBucketPolicyStatus, "GetBucketPolicyStatus", Get, "/{Bucket}?policyStatus", 27, "get_bucket_policy_status";
    GetBucketTagging, "GetBucketTagging", Get, "/{Bucket}?tagging", 24, "get_bucket_tagging";
    GetBucketVersioning, "GetBucketVersioning", Get, "/{Bucket}?versioning", 24, "get_bucket_versioning";
    GetBucketWebsite, "GetBucketWebsite", Get, "/{Bucket}?website", 27, "get_bucket_website";
    HeadBucket, "HeadBucket", Head, "/{Bucket}", 24, "head_bucket";
    ListObjects, "ListObjects", Get, "/{Bucket}", 25, "list_objects";
    ListObjectsV2, "ListObjectsV2", Get, "/{Bucket}?list-type=2", 25, "list_objects_v2";
    ListObjectVersions, "ListObjectVersions", Get, "/{Bucket}?versions", 25, "list_object_versions";
    PutBucketAcl, "PutBucketAcl", Put, "/{Bucket}?acl", 27, "put_bucket_acl";
    PutBucketCors, "PutBucketCors", Put, "/{Bucket}?cors", 24, "put_bucket_cors";
    PutBucketEncryption, "PutBucketEncryption", Put, "/{Bucket}?encryption", 27, "put_bucket_encryption";
    PutBucketLifecycleConfiguration, "PutBucketLifecycleConfiguration", Put, "/{Bucket}?lifecycle", 24, "put_bucket_lifecycle_configuration";
    PutBucketPolicy, "PutBucketPolicy", Put, "/{Bucket}?policy", 27, "put_bucket_policy";
    PutBucketTagging, "PutBucketTagging", Put, "/{Bucket}?tagging", 24, "put_bucket_tagging";
    PutBucketVersioning, "PutBucketVersioning", Put, "/{Bucket}?versioning", 24, "put_bucket_versioning";
    PutBucketWebsite, "PutBucketWebsite", Put, "/{Bucket}?website", 27, "put_bucket_website";
    AbortMultipartUpload, "AbortMultipartUpload", Delete, "/{Bucket}/{Key+}", 26, "abort_multipart_upload";
    CompleteMultipartUpload, "CompleteMultipartUpload", Post, "/{Bucket}/{Key+}", 26, "complete_multipart_upload";
    CopyObject, "CopyObject", Put, "/{Bucket}/{Key+}", 25, "copy_object";
    CreateMultipartUpload, "CreateMultipart", Post, "/{Bucket}/{Key+}?uploads", 26, "create_multipart_upload";
    DeleteObjects, "DeleteObjects", Post, "/{Bucket}?delete", 25, "delete_objects";
    DeleteObject, "DeleteObject", Delete, "/{Bucket}/{Key+}", 25, "delete_object";
    DeleteObjectTagging, "DeleteObjectTagging", Delete, "/{Bucket}/{Key+}?tagging", 25, "delete_object_tagging";
    GetObject, "GetObject", Get, "/{Bucket}/{Key+}", 25, "get_object";
    GetObjectAcl, "GetObjectAcl", Get, "/{Bucket}/{Key+}?acl", 27, "get_object_acl";
    GetObjectLegalHold, "GetObjectLegalHold", Get, "/{Bucket}/{Key+}?legal-hold", 27, "get_object_legal_hold";
    GetObjectLockConfiguration, "GetObjectLockConfiguration", Get, "/{Bucket}?object-lock", 27, "get_object_lock_configuration";
    GetObjectRetention, "GetObjectRetention", Get, "/{Bucket}/{Key+}?retention", 27, "get_object_retention";
    GetObjectTagging, "GetObjectTagging", Get, "/{Bucket}/{Key+}?tagging", 25, "get_object_tagging";
    HeadObject, "HeadObject", Head, "/{Bucket}/{Key+}", 25, "head_object";
    ListMultipartUploads, "ListMultipart", Get, "/{Bucket}?uploads", 26, "list_multipart_uploads";
    OptionsObject, "OPTIONS object", Options, "/{Bucket}/{Key+}", 25, "options_object";
    PostObject, "POST object", Post, "/{Bucket}", 25, "post_object";
    PutObject, "PutObject", Put, "/{Bucket}/{Key+}", 25, "put_object";
    PutObjectAcl, "PutObjectAcl", Put, "/{Bucket}/{Key+}?acl", 27, "put_object_acl";
    PutObjectTagging, "PutObjectTagging", Put, "/{Bucket}/{Key+}?tagging", 25, "put_object_tagging";
    PutObjectLegalHold, "PutObjectLegalHold", Put, "/{Bucket}/{Key+}?legal-hold", 27, "put_object_legal_hold";
    PutObjectLockConfiguration, "PutObjectLockConfiguration", Put, "/{Bucket}?object-lock", 27, "put_object_lock_configuration";
    PutObjectRetention, "PutObjectRetention", Put, "/{Bucket}/{Key+}?retention", 27, "put_object_retention";
    RestoreObject, "RestoreObject", Post, "/{Bucket}/{Key+}?restore", 25, "restore_object";
    UploadPart, "UploadPart", Put, "/{Bucket}/{Key+}", 26, "upload_part";
    UploadPartCopy, "UploadPartCopy", Put, "/{Bucket}/{Key+}", 26, "upload_part_copy";
}

impl Action {
    /// Resolve a table name or a documented spelling without granting execution.
    pub fn lookup(name: &str) -> Result<Self> {
        if name == "PutObjectCopy" {
            return Ok(Self::CopyObject);
        }
        Self::ALL
            .iter()
            .copied()
            .find(|action| name == action.name() || name == action.standard())
            .ok_or(Error::Unsupported)
    }
}
