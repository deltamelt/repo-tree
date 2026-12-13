//! Log in to a forge to obtain a token usable by the identities.
use std::error::Error;

use clap::Args;

use crate::cli::credential::GITHUB_HOST;
use crate::config::Config;
use crate::forge::Forge;
use crate::oauth::TokenStore;
use crate::oauth::device_login;
use crate::secrets::Secrets;
use crate::ui::Ui;
use crate::ui_hint;
use crate::ui_info;

/// Log in to GitHub or GitLab in the browser, to obtain a token the
/// identities can use under the given name, as a token of the secrets file.
/// The token expires and is renewed when used.
#[derive(Args)]
pub struct LoginArgs {
    /// Name to store the token under.
    name: String,

    /// Host to log in to.
    #[arg(long, default_value = GITHUB_HOST)]
    host: String,
}

/// Log in and store the token.
async fn login(
    ui: &Ui<'_>,
    config: &Config,
    args: &LoginArgs,
) -> Result<(), Box<dyn Error>> {
    let host = &args.host;

    let Some(forge @ (Forge::GitHub | Forge::GitLab)) = config.forge(host)
    else {
        return Err(format!(
            "Only GitHub and GitLab support rt identity login, {host} is \
             neither a GitHub nor a GitLab host"
        )
        .into());
    };
    let client_id = config.oauth_client_id(host).ok_or_else(|| {
        format!(
            "No OAuth app to log in to {host}, set its client ID in \
             host.'{host}'.oauth_client_id"
        )
    })?;
    if Secrets::load(ui)?.in_file(&args.name) {
        return Err(format!(
            "The secrets file already has a token \"{}\", log in with another \
             name",
            args.name
        )
        .into());
    }

    let token = device_login(forge, host, client_id, |uri, code| {
        ui_info!(ui, "Open {uri} and enter the code {code}");
    })
    .await?;

    let mut locked = TokenStore::lock()?;
    locked.store.insert(&args.name, token);
    locked.save()?;

    ui_info!(ui, "Logged in to {host}, the token is \"{}\"", args.name);
    if !config.identities.uses_token(host, &args.name) {
        ui_hint!(
            ui,
            "Use it in an identity: tokens.'{host}' = {{ git = '{0}', api = \
             '{0}' }}",
            args.name
        );
    }

    Ok(())
}

/// Execute the `rt identity login` command.
pub async fn run(ui: &Ui<'_>, config: &Config, args: &LoginArgs) -> i32 {
    match login(ui, config, args).await {
        Ok(()) => 0,
        Err(err) => {
            ui.error(err);
            1
        }
    }
}
