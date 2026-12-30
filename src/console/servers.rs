//! Commands about our servers and our alerts (W7.6, D-208).

use laravel::config::Section;
use laravel::console::{Console, command};

use crate::alerts::{self, Alerts};
use crate::jobs::ReportServer;
use crate::mail::manila;
use crate::servers::{self, Server};

/// Write down how this server is, have the worker do the same, and tell us what is wrong.
#[command("server:watch")]
pub async fn watch(to: Section<Alerts>) -> laravel::Result<u8> {
    servers::report(Server::Web).await?;
    ReportServer {}.dispatch().await?;
    alerts::look_at_the_servers(&to.to).await?;
    alerts::look_at_emergencies(&to.to).await?;
    alerts::look_at_restores(&to.to).await?;
    Ok(0)
}

/// Show how the servers and the queues are, and what is wrong now.
#[command("server:status")]
pub async fn status(console: &mut Console) -> laravel::Result<u8> {
    console.table(
        ["Server", "Disk used", "Clock off", "Said on"],
        servers::reports().await?.into_iter().map(|one| {
            [
                one.server,
                format!("{} %", one.disk_used),
                format!("{} ms", one.clock_off),
                manila(one.reported_at),
            ]
        }),
    );
    console.table(
        ["Queue", "Jobs due", "Oldest since"],
        servers::queues()
            .await?
            .into_iter()
            .map(|(queue, due, since)| [queue, due.to_string(), manila(since)]),
    );
    let silent = servers::is_silent().await?;
    if silent {
        console.error("The web server has not said how it is for more than 15 minutes. Look at its scheduler first: without it no alert is sent, and what is wrong since then is not below.");
    }
    let wrong = alerts::lasting().await?;
    if wrong.is_empty() && !silent {
        console.success("Nothing is wrong that we were told of.");
        return Ok(0);
    }
    for (subject, since) in wrong {
        console.error(format!("{subject}, since {}.", manila(since)));
    }
    Ok(1)
}

/// Send a test to everyone who gets our alerts, to see that it reaches them.
#[command("alerts:try")]
pub async fn try_out(to: Section<Alerts>, console: &mut Console) -> laravel::Result<u8> {
    if to.to.is_empty() {
        console.error("ALERTS_TO names nobody.");
        return Ok(1);
    }
    let many = alerts::try_out(&to.to).await?;
    console.success(format!(
        "Sent to {many}. Ask each of them whether it arrived, and where."
    ));
    Ok(0)
}
