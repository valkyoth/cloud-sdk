use super::IdentityError;

/// Regions in the locked Scaleway catalog. Availability depends on the service.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Region {
    /// Paris.
    FrPar,
    /// Amsterdam.
    NlAms,
    /// Warsaw.
    PlWaw,
    /// Milan.
    ItMil,
}

impl Region {
    /// Parses an exact regional wire code.
    pub fn parse(value: &str) -> Result<Self, IdentityError> {
        match value {
            "fr-par" => Ok(Self::FrPar),
            "nl-ams" => Ok(Self::NlAms),
            "pl-waw" => Ok(Self::PlWaw),
            "it-mil" => Ok(Self::ItMil),
            _ => Err(IdentityError::UnknownRegion),
        }
    }

    /// Returns the canonical regional wire code.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FrPar => "fr-par",
            Self::NlAms => "nl-ams",
            Self::PlWaw => "pl-waw",
            Self::ItMil => "it-mil",
        }
    }
}

macro_rules! zones {
    ($($zone:ident => ($code:literal, $region:ident)),+ $(,)?) => {
        /// Closed set of availability zones in the locked control schemas.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum Zone {
            $(
                #[doc = concat!("Zone ", $code, ".")]
                $zone,
            )+
        }

        impl Zone {
            /// Parses an exact zonal wire code.
            pub fn parse(value: &str) -> Result<Self, IdentityError> {
                match value {
                    $($code => Ok(Self::$zone),)+
                    _ => Err(IdentityError::UnknownZone),
                }
            }

            /// Returns the canonical zonal wire code.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$zone => $code,)+ }
            }

            /// Returns the parent region, without converting a zonal scope into a regional one.
            #[must_use]
            pub const fn region(self) -> Region {
                match self { $(Self::$zone => Region::$region,)+ }
            }
        }
    };
}

zones! {
    FrPar1 => ("fr-par-1", FrPar),
    FrPar2 => ("fr-par-2", FrPar),
    FrPar3 => ("fr-par-3", FrPar),
    NlAms1 => ("nl-ams-1", NlAms),
    NlAms2 => ("nl-ams-2", NlAms),
    NlAms3 => ("nl-ams-3", NlAms),
    PlWaw1 => ("pl-waw-1", PlWaw),
    PlWaw2 => ("pl-waw-2", PlWaw),
    PlWaw3 => ("pl-waw-3", PlWaw),
    ItMil1 => ("it-mil-1", ItMil),
    ItMil2 => ("it-mil-2", ItMil),
    ItMil3 => ("it-mil-3", ItMil),
}

/// A route or resource's exact geographic scope, independent of HTTP origin.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Locality {
    /// No region or zone segment.
    Global,
    /// Exactly one region.
    Regional(Region),
    /// Exactly one zone.
    Zonal(Zone),
}

/// Locality dimension and finite allowlist from a reviewed operation contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalityPolicy<'a> {
    /// Only global routes.
    Global,
    /// Only the specified regions. Empty denies all.
    Regions(&'a [Region]),
    /// Only the specified zones. Empty denies all.
    Zones(&'a [Zone]),
}

impl LocalityPolicy<'_> {
    /// Tests membership with no global, regional or zonal fallback.
    #[must_use]
    pub fn admits(self, locality: Locality) -> bool {
        match (self, locality) {
            (Self::Global, Locality::Global) => true,
            (Self::Regions(allowed), Locality::Regional(region)) => allowed.contains(&region),
            (Self::Zones(allowed), Locality::Zonal(zone)) => allowed.contains(&zone),
            _ => false,
        }
    }
}
