use super::{Error, Result};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Scope {
    Global,
    Bucket,
    Object,
}

macro_rules! permissions {
    ($($name:ident => ($token:literal, $scope:ident),)+) => {
        /// Closed IAM vocabulary, independent of the executable S3 operations.
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        #[non_exhaustive]
        pub enum Permission {
            $(
                #[doc = $token]
                $name,
            )+
        }

        impl Permission {
            /// Exact wire token.
            #[must_use]
            pub const fn token(self)->&'static str {
                match self {$(Self::$name=>$token,)+}
            }

            /// Resolve a current supported permission, never an arbitrary glob.
            pub fn parse(token:&str)->Result<Self> {
                match token {$($token=>Ok(Self::$name),)+ _=>Err(Error::Unsupported)}
            }

            pub(super) const fn scope(self)->Scope {
                match self {$(Self::$name=>Scope::$scope,)+}
            }
        }
    };
}

permissions! {
    All => ("*", Global),
    AllS3 => ("s3:*", Global),
    DeleteBucketWebsite => ("s3:DeleteBucketWebsite", Bucket),
    GetBucketAcl => ("s3:GetBucketAcl", Bucket),
    GetBucketCors => ("s3:GetBucketCORS", Bucket),
    GetBucketLocation => ("s3:GetBucketLocation", Bucket),
    GetBucketObjectLockConfiguration => ("s3:GetBucketObjectLockConfiguration", Bucket),
    GetBucketTagging => ("s3:GetBucketTagging", Bucket),
    GetBucketVersioning => ("s3:GetBucketVersioning", Bucket),
    GetBucketWebsite => ("s3:GetBucketWebsite", Bucket),
    GetEncryptionConfiguration => ("s3:GetEncryptionConfiguration", Bucket),
    GetLifecycleConfiguration => ("s3:GetLifecycleConfiguration", Bucket),
    ListBucket => ("s3:ListBucket", Bucket),
    ListBucketMultipartUploads => ("s3:ListBucketMultipartUploads", Bucket),
    ListBucketVersions => ("s3:ListBucketVersions", Bucket),
    PutBucketAcl => ("s3:PutBucketAcl", Bucket),
    PutBucketCors => ("s3:PutBucketCORS", Bucket),
    PutBucketObjectLockConfiguration => ("s3:PutBucketObjectLockConfiguration", Bucket),
    PutBucketTagging => ("s3:PutBucketTagging", Bucket),
    PutBucketVersioning => ("s3:PutBucketVersioning", Bucket),
    PutBucketWebsite => ("s3:PutBucketWebsite", Bucket),
    PutEncryptionConfiguration => ("s3:PutEncryptionConfiguration", Bucket),
    PutLifecycleConfiguration => ("s3:PutLifecycleConfiguration", Bucket),
    AbortMultipartUpload => ("s3:AbortMultipartUpload", Object),
    DeleteObject => ("s3:DeleteObject", Object),
    DeleteObjectTagging => ("s3:DeleteObjectTagging", Object),
    DeleteObjectVersion => ("s3:DeleteObjectVersion", Object),
    DeleteObjectVersionTagging => ("s3:DeleteObjectVersionTagging", Object),
    GetObject => ("s3:GetObject", Object),
    GetObjectAcl => ("s3:GetObjectAcl", Object),
    GetObjectLegalHold => ("s3:GetObjectLegalHold", Object),
    GetObjectRetention => ("s3:GetObjectRetention", Object),
    GetObjectTagging => ("s3:GetObjectTagging", Object),
    GetObjectVersion => ("s3:GetObjectVersion", Object),
    GetObjectVersionTagging => ("s3:GetObjectVersionTagging", Object),
    ListMultipartUploadParts => ("s3:ListMultipartUploadParts", Object),
    PutObject => ("s3:PutObject", Object),
    PutObjectAcl => ("s3:PutObjectAcl", Object),
    PutObjectLegalHold => ("s3:PutObjectLegalHold", Object),
    PutObjectRetention => ("s3:PutObjectRetention", Object),
    PutObjectTagging => ("s3:PutObjectTagging", Object),
    PutObjectVersionTagging => ("s3:PutObjectVersionTagging", Object),
    RestoreObject => ("s3:RestoreObject", Object),
}
