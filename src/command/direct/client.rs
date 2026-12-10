use super::*;

fn config_inputs(
    options: &DirectOptions,
    env: &super::Environment,
) -> Result<(Option<url::Url>, Option<String>), DirectError> {
    let server = clean(options.base_url.clone(), options.server_option_label)?
        .map(|server| server.parse())
        .transpose()?;
    let key = clean(
        options
            .api_key
            .clone()
            .or_else(|| env.string("MINERU_VL_API_KEY")),
        "--api-key",
    )?;
    Ok((server, key))
}

fn config(
    options: &DirectOptions,
    env: &super::Environment,
    mut http: VlmHttpConfig,
) -> Result<VlmHttpConfig, DirectError> {
    let (server, key) = config_inputs(options, env)?;
    let model = clean(options.model.clone(), "--model")?;
    if let Some(server) = server {
        http.server_url = Some(server);
        http.invalid_server_url = false;
    }
    if let Some(model) = model {
        http.model_name = Some(model);
    }
    http.model_name = http
        .model_name
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty());
    http.skip_model_name_checking = http.model_name.is_some();
    if let Some(key) = key {
        http.headers
            .push(VlmHeader::new("Authorization", format!("Bearer {key}"))?);
    }
    Ok(http)
}

pub(super) async fn ensure_vlm_client(
    client: &mut Option<MinerUVlmClient>,
    client_http: &mut Option<VlmHttpConfig>,
    options: &DirectOptions,
    env: &super::Environment,
    concurrency_model: ConcurrencyModel,
    temperature_retry: bool,
) -> Result<(), DirectError> {
    if client.is_some() {
        return Ok(());
    }
    let http = config(
        options,
        env,
        client_http
            .take()
            .ok_or_else(|| err("VLM client configuration was already consumed"))?,
    )?;
    let connected = MinerUVlmClient::connect_with_temperature_retry(
        http,
        MinerUVlmConfig {
            concurrency_model,
            ..Default::default()
        },
        temperature_retry,
    )
    .await
    .map_err(|error| -> DirectError { Box::new(error) })?;
    *client = Some(connected);
    Ok(())
}
