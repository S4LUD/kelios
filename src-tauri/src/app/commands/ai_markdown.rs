fn validate_ai_markdown_link(value:&str)->Result<reqwest::Url,&'static str> {
    if value.len()>4096||value.chars().any(char::is_control){return Err("Invalid link.");}
    let url=reqwest::Url::parse(value).map_err(|_|"Invalid link.")?;
    if !url.username().is_empty()||url.password().is_some(){return Err("Links with embedded credentials are blocked.");}
    match url.scheme() {
        "https"|"http" if url.host_str().is_some()=>Ok(url),
        "mailto" if !url.path().is_empty() && url.query_pairs().all(|(key,_)|matches!(key.as_ref(),"subject"|"body"|"cc"|"bcc"))=>Ok(url),
        _=>Err("This link type is blocked."),
    }
}
#[tauri::command]
fn open_ai_markdown_link(url:String,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<()> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor window required.");}
    let url=match validate_ai_markdown_link(&url){Ok(url)=>url,Err(error)=>return OpResult::err(error)};
    match app.opener().open_url(url.as_str(),None::<&str>){Ok(())=>OpResult::ok(()),Err(_)=>OpResult::err("Could not open this link.")}
}

fn public_markdown_address(ip:std::net::IpAddr)->bool {
    match ip {
        std::net::IpAddr::V4(ip)=>{let bytes=ip.octets();!ip.is_private()&&!ip.is_loopback()&&!ip.is_link_local()&&!ip.is_multicast()&&!ip.is_unspecified()&&!ip.is_broadcast()&&bytes[0]!=0&&bytes[0]<224&&!(bytes[0]==100&&(64..=127).contains(&bytes[1]))&&!(bytes[0]==198&&(18..=19).contains(&bytes[1]))&&!(bytes[0]==192&&bytes[1]==0&&bytes[2]==0)},
        std::net::IpAddr::V6(ip)=>{if let Some(mapped)=ip.to_ipv4(){return public_markdown_address(mapped.into());}let segments=ip.segments();(segments[0]&0xe000)==0x2000&&segments[0]!=0x2002&&!(segments[0]==0x2001&&segments[1]==0)},
    }
}
static MARKDOWN_IMAGE_SLOTS:tokio::sync::Semaphore=tokio::sync::Semaphore::const_new(2);
async fn fetch_markdown_image(value:String)->Result<String,&'static str> {
    use base64::Engine;
    let url=validate_ai_markdown_link(&value)?;
    if url.scheme()!="https" {return Err("Image must use HTTPS.");}
    let host=url.host_str().ok_or("Invalid image URL.")?.to_owned();
    let addresses=tokio::net::lookup_host((host.as_str(),url.port_or_known_default().unwrap_or(443))).await.map_err(|_|"Image host unavailable.")?.collect::<Vec<_>>();
    if addresses.is_empty()||addresses.iter().any(|address|!public_markdown_address(address.ip())) {return Err("Local/private image addresses are blocked.");}
    let _slot=MARKDOWN_IMAGE_SLOTS.acquire().await.map_err(|_|"Image loader unavailable.")?;
    let client=reqwest::Client::builder().https_only(true).redirect(reqwest::redirect::Policy::none()).retry(reqwest::retry::never()).no_proxy().resolve_to_addrs(&host,&addresses).connect_timeout(std::time::Duration::from_secs(10)).timeout(std::time::Duration::from_secs(20)).tls_backend_rustls().tls_sslkeylogfile(false).build().map_err(|_|"Image loader unavailable.")?;
    let mut response=client.get(url).send().await.map_err(|_|"Image unavailable.")?;
    const MAX_IMAGE:usize=8*1024*1024;
    if !response.status().is_success()||response.content_length().is_some_and(|size|size>MAX_IMAGE as u64) {return Err("Image unavailable or too large.");}
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Image transfer failed.")? {if chunk.len()>MAX_IMAGE-bytes.len(){return Err("Image too large.");}bytes.extend_from_slice(&chunk);}
    let reader=image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|_|"Invalid image.")?;
    let mime=match reader.format(){Some(image::ImageFormat::Png)=>"image/png",Some(image::ImageFormat::Jpeg)=>"image/jpeg",Some(image::ImageFormat::Gif)=>"image/gif",Some(image::ImageFormat::WebP)=>"image/webp",_=>return Err("Unsupported image format.")};
    let (width,height)=reader.into_dimensions().map_err(|_|"Invalid image.")?;
    if width==0||height==0||width>8192||height>8192||u64::from(width)*u64::from(height)>16_000_000 {return Err("Image dimensions exceed the display limit.");}
    Ok(format!("data:{mime};base64,{}",base64::engine::general_purpose::STANDARD.encode(bytes)))
}
#[tauri::command]
async fn load_ai_markdown_image(url:String,window:tauri::WebviewWindow)->OpResult<String> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor window required.");}
    match tokio::time::timeout(std::time::Duration::from_secs(25),fetch_markdown_image(url)).await {Ok(Ok(data))=>OpResult::ok(data),Ok(Err(error))=>OpResult::err(error),Err(_)=>OpResult::err("Image load timed out.")}
}
#[cfg(test)]
mod markdown_link_tests {
    use super::validate_ai_markdown_link;
    #[test]
    fn only_user_clicked_web_and_email_destinations_are_allowed() {
        for value in ["https://example.com/docs","http://example.com","mailto:hello@example.com?subject=Hello"]{assert!(validate_ai_markdown_link(value).is_ok());}
        for value in ["javascript:alert(1)","file:///C:/secret","data:text/html,evil","tauri://localhost","https://key@example.com","mailto:a@example.com?attachment=C:/secret"]{assert!(validate_ai_markdown_link(value).is_err());}
    }
    #[test]
    fn image_destinations_cannot_reach_private_or_mapped_networks() {
        for ip in ["127.0.0.1","10.0.0.1","192.168.1.1","169.254.169.254","100.64.0.1","::1","fc00::1","fe80::1","::ffff:127.0.0.1"] {assert!(!super::public_markdown_address(ip.parse().unwrap()));}
        assert!(super::public_markdown_address("8.8.8.8".parse().unwrap()));
    }
}
