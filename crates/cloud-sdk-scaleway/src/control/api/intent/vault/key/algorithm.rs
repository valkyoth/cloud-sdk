use super::*;

macro_rules! catalog {
    ($($usage:literal => [$($variant:ident : $name:literal),+]),+ $(,)?) => {
        /// Closed allow-list for the reviewed v1alpha1 key usage oneof.
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub enum Algorithm {
            $($(#[doc = concat!($usage, ": ", $name, ".")] $variant,)+)+
        }
        impl Algorithm {
            /// Exact usage field or catalog filter.
            #[must_use]
            pub const fn usage(self) -> &'static str {
                match self { $($(Self::$variant => $usage,)+)+ }
            }
            /// Exact name, not a local cryptographic implementation.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $($(Self::$variant => $name,)+)+ }
            }
            fn from_name(name:&str)->Result<Self> {
                match name { $($($name => Ok(Self::$variant),)+)+ _ => Err(ContractError::Value) }
            }
        }
        const USAGES:&[&str]=&[$($usage),+];
    }
}
catalog! {
    "symmetric_encryption" => [Aes256Gcm:"aes_256_gcm"],
    "asymmetric_encryption" => [Oaep2048:"rsa_oaep_2048_sha256",Oaep3072:"rsa_oaep_3072_sha256",Oaep4096:"rsa_oaep_4096_sha256"],
    "asymmetric_signing" => [
        EcP256:"ec_p256_sha256",EcP384:"ec_p384_sha384",EcSecp256k1:"ec_secp256k1_sha256",
        Pss2048:"rsa_pss_2048_sha256",Pss3072:"rsa_pss_3072_sha256",Pss4096:"rsa_pss_4096_sha256",
        Pkcs1_2048:"rsa_pkcs1_2048_sha256",Pkcs1_3072:"rsa_pkcs1_3072_sha256",Pkcs1_4096:"rsa_pkcs1_4096_sha256",
        Dsa44:"ml_dsa_44",Dsa65:"ml_dsa_65",Dsa87:"ml_dsa_87"
    ],
    "key_encapsulation" => [Kem768:"ml_kem_768",Kem1024:"ml_kem_1024"],
}

pub(super) fn usage(v: &str) -> Result<()> {
    valid(USAGES.contains(&v))
}

pub(super) fn observed(data: &Value) -> Result<Algorithm> {
    for name in USAGES {
        if let Some(value) = present(data, name)? {
            let alg = value.with_text(Algorithm::from_name)??;
            valid(alg.usage() == *name)?;
            return Ok(alg);
        }
    }
    Err(ContractError::Missing)
}

pub(super) fn catalog(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<k::ListAlgorithmsResponse>(data)?;
    let list = data.required("algorithms")?.array()?;
    unique(list, Some("name"), 64)?;
    for item in list {
        let algorithm = item.required("name")?.with_text(Algorithm::from_name)??;
        let usage = item.required("usage")?;
        equal(usage, algorithm.usage())?;
        selected(s, "usages", usage)?;
        item.required("recommended")?.boolean()?;
    }
    Ok(())
}
