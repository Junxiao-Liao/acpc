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
    let lower = origin.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    let host = if let Some(ipv6) = authority.strip_prefix('[') {
        ipv6.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}
