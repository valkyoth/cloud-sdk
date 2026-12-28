use cloud_sdk::Method;

use super::{Error, Result};

macro_rules! actions {
    ($($id:ident, $alias:literal, $method:ident, $uri:literal, $owner:literal, $operation:literal,
       $contract:literal, $digest:literal;)+) => {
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

            /// Stable source-ledger identity, including nonstandard S3 form names.
            #[must_use]
            pub const fn contract_id(self) -> &'static str {
                match self { $(Self::$id => $contract,)+ }
            }

            /// Reviewed source-contract digest. Re-pin after a compatibility review.
            #[must_use]
            pub const fn contract_sha256(self) -> &'static str {
                match self { $(Self::$id => $digest,)+ }
            }

            pub(super) const fn operation(self) -> &'static str {
                match self { $(Self::$id => $operation,)+ }
            }
        }
    };
}

// Audited by scripts/scaleway_s3_inventory.py. A model entry alone grants no access.
actions! {
    ListBuckets, "GetService", Get, "/", 24, "list_buckets",
        "s3/2006-03-01/ListBuckets", "04619876a42b3263740a5ed66c2335dba03c45b8b14106bffc992ab5eff22ad8";
    CreateBucket, "CreateBucket", Put, "/{Bucket}", 24, "create_bucket",
        "s3/2006-03-01/CreateBucket", "06f77cffc6f4959a03a3a7c51a017cd3503ae5756d07069e589c02b6716cba6f";
    DeleteBucket, "DeleteBucket", Delete, "/{Bucket}", 24, "delete_bucket",
        "s3/2006-03-01/DeleteBucket", "67c559409794892147a8daa87824b8c244c60f808ec8d51c1ad33a93c6009d30";
    DeleteBucketCors, "DeleteBucketCors", Delete, "/{Bucket}?cors", 24, "delete_bucket_cors",
        "s3/2006-03-01/DeleteBucketCors", "9c3b5519bfa0dc02dcb1f467250f2c5f05c66ae011b9a43083e5fa1995a6a0d3";
    DeleteBucketEncryption, "DeleteBucketEncryption", Delete, "/{Bucket}?encryption", 27, "delete_bucket_encryption",
        "s3/2006-03-01/DeleteBucketEncryption", "61f956422e5d26747fbcaf4615a86b4247c814c8aee7b8f9bde7b1903e7dd831";
    DeleteBucketLifecycle, "DeleteBucketLifecycle", Delete, "/{Bucket}?lifecycle", 24, "delete_bucket_lifecycle",
        "s3/2006-03-01/DeleteBucketLifecycle", "45057dddb8a7a2849dedc929dd9b5eede5f47e82dfa290b8a2185e53b372fa28";
    DeleteBucketPolicy, "DeleteBucketPolicy", Delete, "/{Bucket}?policy", 27, "delete_bucket_policy",
        "s3/2006-03-01/DeleteBucketPolicy", "f1fa7ba32d37a53baa24fefeeb619b7d3994d103fab31edf0f43230533e491c9";
    DeleteBucketTagging, "DeleteBucketTagging", Delete, "/{Bucket}?tagging", 24, "delete_bucket_tagging",
        "s3/2006-03-01/DeleteBucketTagging", "f0fbb58d2b2ff863332a7d72290e5b5c89f7dcaf85c676f2e8ece534e6f1f578";
    DeleteBucketWebsite, "DeleteBucketWebsite", Delete, "/{Bucket}?website", 27, "delete_bucket_website",
        "s3/2006-03-01/DeleteBucketWebsite", "d5df10bad11f3b714a4f67ffb498cb6ac265c6620b9023a65fc0f4c9f595c7b8";
    GetBucketAcl, "GetBucketAcl", Get, "/{Bucket}?acl", 27, "get_bucket_acl",
        "s3/2006-03-01/GetBucketAcl", "55e93c3c269ce419d847994014968ac68e31bbf7a15690d915deff26c02bf3dc";
    GetBucketCors, "GetBucketCors", Get, "/{Bucket}?cors", 24, "get_bucket_cors",
        "s3/2006-03-01/GetBucketCors", "f463d38df7cca4d41266f1ed3b0d8bc5f595f1cb0d8cb0b994f65f21402c79ab";
    GetBucketEncryption, "GetBucketEncryption", Get, "/{Bucket}?encryption", 27, "get_bucket_encryption",
        "s3/2006-03-01/GetBucketEncryption", "88dc07d121c4c6a3f922a5211d7a7d6683c5cac8f83b935602ba3354a2664611";
    GetBucketLifecycleConfiguration, "GetBucketLifecycleConfiguration", Get, "/{Bucket}?lifecycle", 24, "get_bucket_lifecycle_configuration",
        "s3/2006-03-01/GetBucketLifecycleConfiguration", "d82cac3ca993b1466c3d99a81d6d9bfa35f469d0d3bf785e91c3b30f08edd39a";
    GetBucketLocation, "GetBucketLocation", Get, "/{Bucket}?location", 24, "get_bucket_location",
        "s3/2006-03-01/GetBucketLocation", "4983cfc26640b83a494de917c0e6fafb890e34a5ed4b12f90543fe9da7763b5c";
    GetBucketPolicy, "GetBucketPolicy", Get, "/{Bucket}?policy", 27, "get_bucket_policy",
        "s3/2006-03-01/GetBucketPolicy", "dba11b561a85407ea83e506b6fa91a226aee38d5affaa77d74e51b009d0eef47";
    GetBucketPolicyStatus, "GetBucketPolicyStatus", Get, "/{Bucket}?policyStatus", 27, "get_bucket_policy_status",
        "s3/2006-03-01/GetBucketPolicyStatus", "49370ddb733c0705e463fa302e57b7fbe605277707eb0d3c86fe9439e73d365e";
    GetBucketTagging, "GetBucketTagging", Get, "/{Bucket}?tagging", 24, "get_bucket_tagging",
        "s3/2006-03-01/GetBucketTagging", "7092c6fc19197e42489d7e4716fb999cd5788893a1c0d02808a584516554980b";
    GetBucketVersioning, "GetBucketVersioning", Get, "/{Bucket}?versioning", 24, "get_bucket_versioning",
        "s3/2006-03-01/GetBucketVersioning", "44ddb6e1af5d3d4851c39f612bc5bf5eea33ee0b417c8cb23a49fd0d7ee22da3";
    GetBucketWebsite, "GetBucketWebsite", Get, "/{Bucket}?website", 27, "get_bucket_website",
        "s3/2006-03-01/GetBucketWebsite", "7f9bf064a760a00cfa5f650ffac23d9677d65c360402fc3d95b8480efed2d69d";
    HeadBucket, "HeadBucket", Head, "/{Bucket}", 24, "head_bucket",
        "s3/2006-03-01/HeadBucket", "8678e331cd043f14a45a7f21fe6ee85bb2a759466ad2318ae18f032d1e87799b";
    ListObjects, "ListObjects", Get, "/{Bucket}", 25, "list_objects",
        "s3/2006-03-01/ListObjects", "269d5edf6d5953d7677596d27e8e99127de6dfc83d00d8ccecd47023bf73ed0a";
    ListObjectsV2, "ListObjectsV2", Get, "/{Bucket}?list-type=2", 25, "list_objects_v2",
        "s3/2006-03-01/ListObjectsV2", "36e6fcf9bde730bef453b26145d5b16ec7719cf7478c4d0d59b7c921848ec878";
    ListObjectVersions, "ListObjectVersions", Get, "/{Bucket}?versions", 25, "list_object_versions",
        "s3/2006-03-01/ListObjectVersions", "3abfee4074ef57fae964321154698b1ee5e212b3832c4933f5705d546c2212f1";
    PutBucketAcl, "PutBucketAcl", Put, "/{Bucket}?acl", 27, "put_bucket_acl",
        "s3/2006-03-01/PutBucketAcl", "972e9be242c06fbd5812c4e98768472590c82026a7857fb41ec2070254074d82";
    PutBucketCors, "PutBucketCors", Put, "/{Bucket}?cors", 24, "put_bucket_cors",
        "s3/2006-03-01/PutBucketCors", "3022da20228fba7d3258bf5dc99b2cdd0b7a8f8f640313b9199246bda93fb797";
    PutBucketEncryption, "PutBucketEncryption", Put, "/{Bucket}?encryption", 27, "put_bucket_encryption",
        "s3/2006-03-01/PutBucketEncryption", "c0a0b2922562fd8fedfb629b9b3eaff09ec176bd8bd9646ca3b9ff240512a41c";
    PutBucketLifecycleConfiguration, "PutBucketLifecycleConfiguration", Put, "/{Bucket}?lifecycle", 24, "put_bucket_lifecycle_configuration",
        "s3/2006-03-01/PutBucketLifecycleConfiguration", "8c0854c69233df29dcf8c714ebeac5a5e4fe953eaef098148f8f8043f0d2395a";
    PutBucketPolicy, "PutBucketPolicy", Put, "/{Bucket}?policy", 27, "put_bucket_policy",
        "s3/2006-03-01/PutBucketPolicy", "f826f84c95fe1aac6f6d6bb6ef95b7e24399f41b8d6f5c59c76733fbc8c424ff";
    PutBucketTagging, "PutBucketTagging", Put, "/{Bucket}?tagging", 24, "put_bucket_tagging",
        "s3/2006-03-01/PutBucketTagging", "1227427ebecf9c79d8a9e35b8d71858ed665d7cc587e4c415e3a867f1d534ff8";
    PutBucketVersioning, "PutBucketVersioning", Put, "/{Bucket}?versioning", 24, "put_bucket_versioning",
        "s3/2006-03-01/PutBucketVersioning", "307d29a8837509243156a9a2e76cd0a8fb0930b557c6fd0b75efc02c5262c315";
    PutBucketWebsite, "PutBucketWebsite", Put, "/{Bucket}?website", 27, "put_bucket_website",
        "s3/2006-03-01/PutBucketWebsite", "ec024e7ecdf24cffac176488ebaa00b236ee1a4c84ac0b964fed8cf4907bd7cf";
    AbortMultipartUpload, "AbortMultipartUpload", Delete, "/{Bucket}/{Key+}", 26, "abort_multipart_upload",
        "s3/2006-03-01/AbortMultipartUpload", "f4aaa1755c8af41ea9c30b6b0479c3a22b85fe83d68a6c09e645c2f97439035d";
    CompleteMultipartUpload, "CompleteMultipartUpload", Post, "/{Bucket}/{Key+}", 26, "complete_multipart_upload",
        "s3/2006-03-01/CompleteMultipartUpload", "e148d1e1ad8279ccfa36acb17e7beaa405e734d410b6fe2ffbd253c4a8372dd4";
    CopyObject, "CopyObject", Put, "/{Bucket}/{Key+}", 25, "copy_object",
        "s3/2006-03-01/CopyObject", "60157c988ee154b8e5c0957d0e42cfa6b83abac79c88ab14d082297d64d6e963";
    CreateMultipartUpload, "CreateMultipart", Post, "/{Bucket}/{Key+}?uploads", 26, "create_multipart_upload",
        "s3/2006-03-01/CreateMultipartUpload", "67a2cc8ae514b89e0d49ff2c1fc23f4e9c06f8974066713ca70bc759886b04a3";
    DeleteObjects, "DeleteObjects", Post, "/{Bucket}?delete", 25, "delete_objects",
        "s3/2006-03-01/DeleteObjects", "d898992f74511a09ec080e3d135038ef15007f86359fbd2985cbc63fb3d983e2";
    DeleteObject, "DeleteObject", Delete, "/{Bucket}/{Key+}", 25, "delete_object",
        "s3/2006-03-01/DeleteObject", "63ceca3feb02e621d0ea38a26f9749944c15522f9a94746a1fa70251fb57fbe4";
    DeleteObjectTagging, "DeleteObjectTagging", Delete, "/{Bucket}/{Key+}?tagging", 25, "delete_object_tagging",
        "s3/2006-03-01/DeleteObjectTagging", "826254593f7424ba48d07e875870ff5ac3c170d90fbc02407f4bba7c82d78e93";
    GetObject, "GetObject", Get, "/{Bucket}/{Key+}", 25, "get_object",
        "s3/2006-03-01/GetObject", "2729b6f0c9376066113a2566bef91ce87cfbcf5d2e852a3405cb1d657bcdc79d";
    GetObjectAcl, "GetObjectAcl", Get, "/{Bucket}/{Key+}?acl", 27, "get_object_acl",
        "s3/2006-03-01/GetObjectAcl", "05144001dbdbbcaf29216bc69b7352708e1839152b4d9a123565790ce662d169";
    GetObjectLegalHold, "GetObjectLegalHold", Get, "/{Bucket}/{Key+}?legal-hold", 27, "get_object_legal_hold",
        "s3/2006-03-01/GetObjectLegalHold", "84096fe1a6e0a4e3620cbc893456c9f0cef2fec4f6b0ad954891fc6d9f33d4cd";
    GetObjectLockConfiguration, "GetObjectLockConfiguration", Get, "/{Bucket}?object-lock", 27, "get_object_lock_configuration",
        "s3/2006-03-01/GetObjectLockConfiguration", "fbdc0444f9d5c6cdb87fd1bae785ea09d7f016c5cfaf7efcc26a6a88bfbaecdc";
    GetObjectRetention, "GetObjectRetention", Get, "/{Bucket}/{Key+}?retention", 27, "get_object_retention",
        "s3/2006-03-01/GetObjectRetention", "72d7d4dd4af68d75ce9f6149815ffa57b8ae8b3a00d0081c79bcca9a563f9011";
    GetObjectTagging, "GetObjectTagging", Get, "/{Bucket}/{Key+}?tagging", 25, "get_object_tagging",
        "s3/2006-03-01/GetObjectTagging", "f5b0a16f866ed395979a937f1948625626dbb0a7e36d3c9c83190911a1bf2d3a";
    HeadObject, "HeadObject", Head, "/{Bucket}/{Key+}", 25, "head_object",
        "s3/2006-03-01/HeadObject", "46a6aae513dcad5504b7096a2c0fcf8304582bb3c4a14769b3d00bb784b1babf";
    ListMultipartUploads, "ListMultipart", Get, "/{Bucket}?uploads", 26, "list_multipart_uploads",
        "s3/2006-03-01/ListMultipartUploads", "ca98d1fd696a84fef9f9a1098fd0300edea80d2d40ccd38e62d44b942cfeb532";
    OptionsObject, "OPTIONS object", Options, "/{Bucket}/{Key+}", 25, "options_object",
        "s3/2006-03-01/OPTIONS object", "781ca558dd1b4fdd6575ab71cbb5ff4436fd5b22ce4f0c3b04b47d49981a39ee";
    PostObject, "POST object", Post, "/{Bucket}", 25, "post_object",
        "s3/2006-03-01/POST object", "49bd7581f994881a9319f5577e6b27216d014b9e2bd6a70e61cf06c10adc9521";
    PutObject, "PutObject", Put, "/{Bucket}/{Key+}", 25, "put_object",
        "s3/2006-03-01/PutObject", "2756eb9c788edb8909863093aea8c3aa748b05a11d0ea20ccff3c9bb251a8615";
    PutObjectAcl, "PutObjectAcl", Put, "/{Bucket}/{Key+}?acl", 27, "put_object_acl",
        "s3/2006-03-01/PutObjectAcl", "9787e590b476cb8c6d03670687b3645f0b82d2e116ff14ca0842e409c992f875";
    PutObjectTagging, "PutObjectTagging", Put, "/{Bucket}/{Key+}?tagging", 25, "put_object_tagging",
        "s3/2006-03-01/PutObjectTagging", "b7bf1569a8ce03cde19ca21d34b47f6b1aaca50c1d8fcd157f11fbfbe291ce2a";
    PutObjectLegalHold, "PutObjectLegalHold", Put, "/{Bucket}/{Key+}?legal-hold", 27, "put_object_legal_hold",
        "s3/2006-03-01/PutObjectLegalHold", "62e06828bd182ad0cecea2cb8c7014319bcbaf161cc49d15563015471e5d2e1d";
    PutObjectLockConfiguration, "PutObjectLockConfiguration", Put, "/{Bucket}?object-lock", 27, "put_object_lock_configuration",
        "s3/2006-03-01/PutObjectLockConfiguration", "53cd5dd81bf17db33b89351eb4d7e893b1dc56c500250bd00b1bc4177dcb15c0";
    PutObjectRetention, "PutObjectRetention", Put, "/{Bucket}/{Key+}?retention", 27, "put_object_retention",
        "s3/2006-03-01/PutObjectRetention", "afb423ea712acde1d4365f5e99261822295049f83afcc6634421e3265cba612d";
    RestoreObject, "RestoreObject", Post, "/{Bucket}/{Key+}?restore", 25, "restore_object",
        "s3/2006-03-01/RestoreObject", "d5969266bcc7fb332d9d415adeb6354fdad039e5b381426a656e4ecb00c4ad34";
    UploadPart, "UploadPart", Put, "/{Bucket}/{Key+}", 26, "upload_part",
        "s3/2006-03-01/UploadPart", "70bb027d2ada93fb2ecc15c1d5520b60026f5d9a7bd1ce140842edf97ee23885";
    UploadPartCopy, "UploadPartCopy", Put, "/{Bucket}/{Key+}", 26, "upload_part_copy",
        "s3/2006-03-01/UploadPartCopy", "54940127654bef75900f7c831636d93afd6386c5c40c5a7305d1f5f8b260cf91";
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
