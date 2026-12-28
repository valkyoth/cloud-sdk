use super::*;

/// Basic static bucket website configuration. Both values are object names,
/// never URLs. No routing, redirect-all or implicit ACL mutation.
#[derive(Debug, Eq, PartialEq)]
pub struct Website {
    /// Index suffix used under each served directory.
    pub index: Text,
    /// Optional exact error-document key.
    pub error: Option<Text>,
}

const CONFIG: F<'_> = F::record(
    "WebsiteConfiguration",
    &[
        F::record("IndexDocument", &[F::text("Suffix")]),
        F::record("ErrorDocument", &[F::text("Key")]).occurs(Occurs::Optional),
    ],
);

impl Website {
    /// Validate local website document names.
    pub fn new(index: &str, error: Option<&str>) -> Result<Self> {
        let config = Self {
            index: Text::new(index)?,
            error: error.map(Text::new).transpose()?,
        };
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        for value in [Some(&self.index), self.error.as_ref()]
            .into_iter()
            .flatten()
        {
            let path = value.as_str();
            crate::storage::ObjectKey::new(path)?;
            if path.contains(':') || path.ends_with('/') {
                return Err(Error::Input);
            }
        }
        if self.index.as_str().contains('/') {
            return Err(Error::Input);
        }
        Ok(())
    }
}

impl<'a> Storage<'a> {
    /// Read only the supported index and error document schema.
    pub fn get_bucket_website(self) -> Result<Request<'a, Website>> {
        self.plan(Action::GetBucketWebsite, Intent::Read, None, OK, 16 * 1024)?
            .finish(|_, r| {
                xml::document(r.body(), CONFIG, |root| {
                    let settings = Website {
                        index: xml::required(xml::child(root, "IndexDocument")?, "Suffix")?,
                        error: root
                            .single("ErrorDocument")?
                            .map(|n| xml::required(n, "Key"))
                            .transpose()?,
                    };
                    settings.validate().map_err(|_| Error::Response)?;
                    Ok(settings)
                })
            })
    }

    /// Enable or replace local website settings. Does not grant read permissions.
    pub fn put_bucket_website(self, config: &Website) -> Result<Request<'a, ()>> {
        config.validate()?;
        let mut d = self.plan(Action::PutBucketWebsite, Intent::Publish, None, OK, 0)?;
        let mut doc = Document::new("WebsiteConfiguration")?;
        doc.start("IndexDocument")?;
        doc.leaf("Suffix", config.index.as_str())?;
        doc.end()?;
        if let Some(error) = &config.error {
            doc.start("ErrorDocument")?;
            doc.leaf("Key", error.as_str())?;
            doc.end()?;
        }
        d.document("application/xml", doc.finish(CONFIG)?)?;
        d.empty()
    }

    /// Disable bucket website configuration. Does not delete website objects.
    pub fn delete_bucket_website(self) -> Result<Request<'a, ()>> {
        self.plan(
            Action::DeleteBucketWebsite,
            Intent::Security,
            None,
            DELETED,
            0,
        )?
        .empty()
    }
}
