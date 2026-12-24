use subtle::ConstantTimeEq;

pub(crate) fn accepts_streamable_response(header: &str) -> bool {
    header.split(',').any(|entry| {
        let mut parts = entry.trim().split(';');
        let media_type = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
        if !matches!(
            media_type.as_str(),
            "application/json" | "application/*" | "*/*"
        ) {
            return false;
        }
        let mut quality = 1.0f32;
        for parameter in parts {
            let mut pair = parameter.trim().splitn(2, '=');
            if pair
                .next()
                .is_some_and(|name| name.trim().eq_ignore_ascii_case("q"))
            {
                quality = pair
                    .next()
                    .and_then(|value| value.trim().parse::<f32>().ok())
                    .unwrap_or(0.0);
            }
        }
        quality > 0.0
    })
}

pub(crate) fn allowed_local_origin(origin: &str) -> bool {
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str().map(|host| host.to_ascii_lowercase()) else {
        return false;
    };
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
}

pub(crate) fn bearer_token_matches(header: &str, expected: &str) -> bool {
    let mut parts = header.split_whitespace();
    let Some(scheme) = parts.next() else {
        return false;
    };
    let Some(credentials) = parts.next() else {
        return false;
    };
    if parts.next().is_some() || !scheme.eq_ignore_ascii_case("bearer") {
        return false;
    }
    credentials
        .as_bytes()
        .ct_eq(expected.as_bytes())
        .into()
}
