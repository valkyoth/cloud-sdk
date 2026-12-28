use super::*;

fn entry(node: Node<'_, '_>, page: Page<'_>, prefix: &str) -> Result<ObjectEntry> {
    let key = xml::required(node, "Key")?;
    bounded(key.as_str(), 1024).map_err(|_| Error::Response)?;
    if !key.as_str().starts_with(prefix) {
        return Err(Error::Scope);
    }
    let version = xml::optional(node, "VersionId")?;
    let latest = xml::optional(node, "IsLatest")?
        .map(|v| mutate::boolean(v.as_str()))
        .transpose()?;
    let versions = matches!(page, Page::Versions { .. });
    if versions != version.is_some() || versions != latest.is_some() {
        return Err(Error::Response);
    }
    if let Some(v) = &version {
        Version::new(v.as_str()).map_err(|_| Error::Response)?;
    }
    let deleted = node.name() == "DeleteMarker";
    let etag = xml::optional(node, "ETag")?
        .map(|e| Text::copy(ETag::new(e.as_str()).map_err(|_| Error::Response)?.as_str()))
        .transpose()?;
    let size = node.single("Size")?.map(xml::number).transpose()?;
    let class = xml::optional(node, "StorageClass")?
        .map(|v| StorageClass::parse(v.as_str()))
        .transpose()?;
    let algorithms = xml::many(node, "ChecksumAlgorithm", 8, xml::value)?;
    if deleted == etag.is_some()
        || deleted == size.is_some()
        || deleted
            && (class.is_some() || !algorithms.is_empty() || node.single("ChecksumType")?.is_some())
    {
        return Err(Error::Response);
    }
    let owner = if let Some(n) = node.single("Owner")? {
        // ListObjects may emit an empty ID and display label.
        if xml::required(n, "ID")?.as_str().is_empty()
            && xml::optional(n, "DisplayName")?.is_none_or(|v| v.as_str().is_empty())
        {
            None
        } else {
            Some(discover::owner(n, None)?)
        }
    } else {
        None
    };
    if matches!(
        page,
        Page::V2 {
            fetch_owner: true,
            ..
        }
    ) && owner.is_none()
    {
        return Err(Error::Response);
    }
    Ok(ObjectEntry {
        key,
        version,
        latest,
        deleted,
        etag,
        size,
        class,
        owner,
        algorithms,
        modified: Timestamp::parse(xml::required(node, "LastModified")?.as_str())?,
    })
}

fn same(root: Node<'_, '_>, name: &str, expected: Option<&str>) -> Result<()> {
    let actual = xml::optional(root, name)?;
    if actual.as_ref().map(Text::as_str).unwrap_or_default() != expected.unwrap_or_default() {
        return Err(Error::Scope);
    }
    Ok(())
}

fn absent(root: Node<'_, '_>, names: &[&str]) -> Result<()> {
    for name in names {
        if root.single(name)?.is_some() {
            return Err(Error::Response);
        }
    }
    Ok(())
}

fn resume(
    root: Node<'_, '_>,
    page: Page<'_>,
    truncated: bool,
    entries: &[ObjectEntry],
    count: usize,
) -> Result<Option<Resume>> {
    let cursor = match page {
        Page::V1 { marker } => {
            absent(
                root,
                &[
                    "ContinuationToken",
                    "NextContinuationToken",
                    "StartAfter",
                    "KeyCount",
                ],
            )?;
            same(root, "Marker", marker)?;
            let mut next = xml::optional(root, "NextMarker")?;
            if next.is_none() && truncated {
                next = Some(Text::copy(
                    entries.last().ok_or(Error::Response)?.key.as_str(),
                )?);
            }
            if let Some(k) = &next {
                bounded(k.as_str(), 1024).map_err(|_| Error::Response)?;
                if marker.is_some_and(|m| k.as_str() <= m) {
                    return Err(Error::Response);
                }
            }
            next.map(Resume::Marker)
        }
        Page::V2 {
            token, start_after, ..
        } => {
            absent(root, &["Marker", "NextMarker"])?;
            same(root, "ContinuationToken", token)?;
            same(root, "StartAfter", start_after)?;
            if xml::number::<usize>(xml::child(root, "KeyCount")?)? != count {
                return Err(Error::Response);
            }
            let next = xml::optional(root, "NextContinuationToken")?;
            if let Some(t) = &next {
                bounded(t.as_str(), 2048).map_err(|_| Error::Response)?;
                if Some(t.as_str()) == token {
                    return Err(Error::Response);
                }
            }
            next.map(Resume::Continuation)
        }
        Page::Versions { key, version } => {
            same(root, "KeyMarker", key)?;
            same(root, "VersionIdMarker", version.map(Version::as_str))?;
            let next = xml::optional(root, "NextKeyMarker")?;
            let v = xml::optional(root, "NextVersionIdMarker")?;
            if let Some(t) = &v {
                Version::new(t.as_str()).map_err(|_| Error::Response)?;
                if next.is_none() {
                    return Err(Error::Response);
                }
            }
            if let Some(k) = &next {
                bounded(k.as_str(), 1024).map_err(|_| Error::Response)?;
                if Some(k.as_str()) == key
                    && v.as_ref().map(Text::as_str) == version.map(Version::as_str)
                {
                    return Err(Error::Response);
                }
            }
            next.map(|key| Resume::Versions { key, version: v })
        }
    };
    if truncated != cursor.is_some() {
        return Err(Error::Response);
    }
    Ok(cursor)
}

pub(super) fn decode(
    client: Storage<'_>,
    root: Node<'_, '_>,
    filter: Listing<'_>,
    page: Page<'_>,
) -> Result<ObjectPage> {
    if xml::required(root, "Name")?.as_str() != client.bucket().ok_or(Error::Scope)?.as_str() {
        return Err(Error::Scope);
    }
    same(root, "Prefix", filter.prefix)?;
    same(root, "Delimiter", filter.delimiter)?;
    let max = xml::number::<u16>(xml::child(root, "MaxKeys")?)?;
    if max != filter.max.unwrap_or(1000) {
        return Err(Error::Response);
    }
    let truncated = mutate::boolean(xml::required(root, "IsTruncated")?.as_str())?;
    let prefix = filter.prefix.unwrap_or_default();
    let mut entries: Vec<ObjectEntry> = reserve(root.children().count().min(usize::from(max)))?;
    for n in root
        .children()
        .filter(|n| matches!(n.name(), "Contents" | "Version" | "DeleteMarker"))
    {
        if entries.len() >= usize::from(max) {
            return Err(Error::Limit);
        }
        let item = entry(n, page, prefix)?;
        if entries.iter().any(|e| {
            e.key == item.key
                && (e.version == item.version
                    || e.latest == Some(true) && item.latest == Some(true))
        }) {
            return Err(Error::Response);
        }
        entries.push(item);
    }
    let prefixes = xml::many(
        root,
        "CommonPrefixes",
        usize::from(max).saturating_sub(entries.len()),
        |n| {
            let p = xml::required(n, "Prefix")?;
            if !p.as_str().starts_with(prefix)
                || !p.as_str().ends_with(filter.delimiter.ok_or(Error::Scope)?)
            {
                return Err(Error::Scope);
            }
            Ok(p)
        },
    )?;
    let next = resume(
        root,
        page,
        truncated,
        &entries,
        entries.len().saturating_add(prefixes.len()),
    )?;
    Ok(ObjectPage {
        entries,
        prefixes,
        next,
    })
}
