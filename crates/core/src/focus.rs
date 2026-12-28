//! Czy użytkownik jest w terminalu? Tam wkleja się przez Ctrl+Shift+V, a nie Ctrl+V.
//! Wayland nie zdradza aktywnego okna, ale terminale zgłaszają je przez dostępność (AT-SPI).
use anyhow::Result;
use ashpd::zbus::{self, Connection, OwnedObjectPath};
use futures_util::future::join_all;
use std::time::Duration;
use tokio::sync::OnceCell;

const TERMINALS: [&str; 10] = [
    "ptyxis", "gnome-terminal", "kgx", "gnome-console", "ghostty", "tilix", "terminator", "xfce4-terminal", "konsole", "blackbox",
];
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTIVE: u32 = 1 << 1;
type Node = (String, OwnedObjectPath);

fn is_terminal(name: &str) -> bool {
    let name = name.to_lowercase();
    TERMINALS.iter().any(|t| name.contains(t))
}

async fn bus() -> Result<&'static Connection> {
    static BUS: OnceCell<Connection> = OnceCell::const_new();
    BUS.get_or_try_init(|| async {
        let session = Connection::session().await?;
        let reply = session.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.a11y.Bus"), "GetAddress", &()).await?;
        let address: String = reply.body().deserialize()?;
        Ok(zbus::connection::Builder::address(address.as_str()).build().await?)
    })
    .await
}

async fn children(bus: &Connection, node: &Node) -> Result<Vec<Node>> {
    let reply = bus.call_method(Some(node.0.as_str()), &node.1, Some(ACCESSIBLE), "GetChildren", &()).await?;
    Ok(reply.body().deserialize()?)
}

async fn active_terminal(bus: &Connection, app: &Node) -> Result<bool> {
    let props = Some("org.freedesktop.DBus.Properties");
    let reply = bus.call_method(Some(app.0.as_str()), &app.1, props, "Get", &(ACCESSIBLE, "Name")).await?;
    let body = reply.body();
    let name: zbus::Variant = body.deserialize()?;
    if !is_terminal(&String::try_from(name)?) {
        return Ok(false);
    }
    for window in children(bus, app).await? {
        let reply = bus.call_method(Some(window.0.as_str()), &window.1, Some(ACCESSIBLE), "GetState", &()).await?;
        let state: Vec<u32> = reply.body().deserialize()?;
        if state.first().is_some_and(|s| s & ACTIVE != 0) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub async fn in_terminal() -> bool {
    let ask = async {
        let bus = bus().await?;
        let root = ("org.a11y.atspi.Registry".to_owned(), OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root")?);
        let apps = children(bus, &root).await?;
        // Zawieszony program nie może opóźnić wklejania.
        let checks = apps.iter().map(|a| tokio::time::timeout(Duration::from_millis(80), active_terminal(bus, a)));
        anyhow::Ok(join_all(checks).await.into_iter().any(|r| matches!(r, Ok(Ok(true)))))
    };
    matches!(tokio::time::timeout(Duration::from_millis(250), ask).await, Ok(Ok(true)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_terminals() {
        assert!(super::is_terminal("ptyxis") && super::is_terminal("gnome-terminal-server"));
        assert!(!super::is_terminal("Google Chrome") && !super::is_terminal("gnome-text-editor"));
    }
}
