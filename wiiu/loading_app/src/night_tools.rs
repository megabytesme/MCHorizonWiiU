use super::{
    benchmark_reports, store, Edit, GameFiles, Launch, List, LocalService, Page, ResourceStatus,
    Target, WorldLaunch,
};
use serde_json::{json, Value};

#[cfg(not(test))]
const CLIENT_VERSION: &str = env!("HORIZON_NIGHT_CLIENT");
#[cfg(test)]
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

// Remote calls use the same validation and storage transaction as Night's
// local actions. Paths are resolved from registered instance IDs.
impl<G: GameFiles> LocalService<G> {
    pub(crate) fn tool(&mut self, name: &str, args: &Value) -> Result<Value, &'static str> {
        let selected = self.preferences.instance.clone();
        let contains = |allowed: &[&str]| {
            args.as_object()
                .is_some_and(|a| a.keys().all(|k| allowed.contains(&k.as_str())))
        };
        let report_instance = || {
            args.get("instance")
                .map_or(Some(selected.as_str()), Value::as_str)
                .ok_or("Use a valid benchmark installation ID.")
        };
        let shared_servers = || {
            if args
                .get("instance")
                .is_some_and(|value| value.as_str() != Some(&selected))
            {
                return Err("Night has one shared server list. Use the selected instance.");
            }
            Ok(())
        };
        match name {
            "versions" if contains(&["installed"]) => {
                if args.get("installed").is_some_and(|v| v != true) {
                    return Err("The installed Wii U client is the only version available here.");
                }
                Ok(json!([{"tag": CLIENT_VERSION, "installed": true,
                    "prepared": self.installed(&selected) == ResourceStatus::Ready,
                    "minecraft": self.pin.version, "selected": true}]))
            }
            "settings" if contains(&[]) => Ok(json!({
                "selected_version": CLIENT_VERSION,
                "game_architecture": "powerpc-cafe",
                "swap_ab": self.preferences.settings.swap_ab,
                "swap_xy": self.preferences.settings.swap_xy,
                "touch": self.preferences.settings.touch,
            })),
            "wiiu_profiles_list" if contains(&[]) => {
                let online = self.online.selected();
                let profiles: Vec<_> = self.preferences.profiles.iter().enumerate().map(|(i, profile)|
                    json!({"id": format!("offline:{}", profile.identity), "name": profile.name,
                        "kind": "offline", "state": "ready", "selected": online.is_none() && i == self.preferences.profile})
                ).chain(self.online.agent_profiles()).collect();
                Ok(json!({"profiles": profiles}))
            }
            "wiiu_benchmark_reports" if contains(&["instance"]) => {
                let instance = report_instance()?;
                let ids = self.benchmark_report_ids(instance);
                if ids.is_none() && args.get("instance").is_some() {
                    return Err("This benchmark installation is unavailable.");
                }
                Ok(json!({"instance": instance, "reports": ids.unwrap_or_default()}))
            }
            "wiiu_benchmark_report" if contains(&["instance", "id"]) => {
                let instance = report_instance()?;
                let id = args["id"]
                    .as_str()
                    .ok_or("A benchmark report ID is required.")?;
                let report = self
                    .report_json(instance, id)
                    .ok_or("This benchmark report is unavailable.")?;
                Ok(
                    json!({"instance": instance, "id": id, "report": benchmark_reports::for_agent(report)}),
                )
            }
            "wiiu_benchmark_capture" if contains(&["instance", "capture_id", "offset"]) => {
                let instance = args["instance"]
                    .as_str()
                    .ok_or("The capture's benchmark installation ID is required.")?;
                let id = args["capture_id"]
                    .as_str()
                    .ok_or("The benchmark capture ID is required.")?;
                let offset = args.get("offset").map_or(Some(0), Value::as_u64)
                    .ok_or("Use a nonnegative integer byte offset.")?;
                let folder = self.benchmark_folder(instance)
                    .ok_or("This benchmark installation is unavailable.")?;
                let (size, bytes) = benchmark_reports::capture_chunk(&folder, id, offset)
                    .ok_or("This benchmark capture or byte offset is unavailable.")?;
                let end = offset + bytes.len() as u64;
                Ok(json!({
                    "format": "HZP3", "encoding": "base64", "instance": instance,
                    "capture_id": id, "offset": offset, "total_bytes": size,
                    "next_offset": (end < size).then_some(end),
                    "data": horizon_client::lan::base64(&bytes),
                }))
            }
            "instance_list" if contains(&[]) => {
                let versions = self.listing(super::List::Instances);
                let rows: Vec<_> = versions
                    .into_iter()
                    .map(|item| {
                        json!({"id": item.key, "name": item.key, "selected": item.key == selected,
                        "prepared": self.installed(&item.key) == ResourceStatus::Ready})
                    })
                    .collect();
                Ok(json!(rows))
            }
            "instance_select" if contains(&["instance"]) => {
                let id = args["instance"]
                    .as_str()
                    .ok_or("An installed instance is required.")?;
                if self.installed(id) != ResourceStatus::Ready {
                    return Err("The requested installation is missing or incompatible.");
                }
                let mut next = self.preferences.clone();
                next.instance = id.to_owned();
                if !self.save(next) {
                    return Err("Could not save the selected installation.");
                }
                self.target = Target::Menu;
                Ok(json!({"selected": id}))
            }
            "worlds_list" if contains(&["instance"]) => {
                if args
                    .get("instance")
                    .is_some_and(|v| v.as_str() != Some(&selected))
                {
                    return Err("Select this installed instance before listing its worlds.");
                }
                let rows: Vec<_> = self
                    .listing(super::List::Worlds)
                    .into_iter()
                    .map(|item| {
                        json!({"id": item.key, "name": item.label, "detail": item.detail,
                        "available": item.state != super::DISABLED})
                    })
                    .collect();
                Ok(json!(rows))
            }
            "wiiu_test_worlds_list" if contains(&[]) => self.list_test_worlds(),
            "multiplayer_list" if contains(&["instance"]) => {
                shared_servers()?;
                Ok(json!(self.preferences.servers))
            }
            "multiplayer_add" if contains(&["instance", "address", "name"]) => {
                shared_servers()?;
                let address = args["address"]
                    .as_str()
                    .ok_or("A server address is required.")?;
                let name = args
                    .get("name")
                    .map_or(Some("Minecraft Server"), Value::as_str)
                    .ok_or("Enter a valid server name.")?;
                let server = Self::server_record(name, address)?;
                if self.preferences.servers.len() >= store::ENTRIES {
                    return Err("The server list is full.");
                }
                if !self
                    .preferences
                    .servers
                    .iter()
                    .any(|entry| entry.address == server.address)
                {
                    self.save_server(self.preferences.clone(), None, server.clone())?;
                }
                Ok(json!(server))
            }
            "wiiu_multiplayer_edit"
                if contains(&["instance", "address", "current_name", "new_address", "name"]) =>
            {
                shared_servers()?;
                let index = self.bookmark_to_change(args, "address")?;
                if args.get("new_address").is_none() && args.get("name").is_none() {
                    return Err("Supply a new address or name for the bookmark.");
                }
                let current = &self.preferences.servers[index];
                let name = args
                    .get("name")
                    .map_or(Some(current.name.as_str()), Value::as_str)
                    .ok_or("Enter a valid server name.")?;
                let address = args
                    .get("new_address")
                    .map_or(Some(current.address.as_str()), Value::as_str)
                    .ok_or("Enter a valid new server address.")?;
                let updated = Self::server_record(name, address)?;
                if updated == *current {
                    return Ok(json!(updated));
                }
                if self
                    .preferences
                    .servers
                    .iter()
                    .enumerate()
                    .any(|(other, server)| {
                        other != index
                            && server.address == updated.address
                            && (current.address != updated.address || server.name == updated.name)
                    })
                {
                    return Err("Another bookmark would conflict with this address or name.");
                }
                self.save_server(self.preferences.clone(), Some(index), updated.clone())?;
                self.bookmark_changed = true;
                Ok(json!(updated))
            }
            "multiplayer_remove"
                if contains(&["instance", "server", "current_name", "confirm"]) =>
            {
                shared_servers()?;
                if args["confirm"] != true {
                    return Err("Confirm removal of this saved bookmark.");
                }
                let index = self.bookmark_to_change(args, "server")?;
                let removed = self.remove_server(self.preferences.clone(), index)?;
                self.bookmark_changed = true;
                Ok(json!({"removed": removed}))
            }
            _ => Err("This tool's requested options are unavailable on Wii U."),
        }
    }

    fn bookmark_to_change(&self, args: &Value, key: &str) -> Result<usize, &'static str> {
        if matches!(
            self.page,
            Page::Items(List::Servers, _)
                | Page::Server(_)
                | Page::Confirm { profile: false, .. }
                | Page::Edit(Edit::NewServerName | Edit::ServerName(_) | Edit::Address { .. })
        ) {
            return Err("Close Night's local server list or editor before changing a bookmark.");
        }
        let address = args[key]
            .as_str()
            .filter(|address| store::endpoint(address).as_deref() == Some(*address))
            .ok_or("Use the exact address from multiplayer_list.")?;
        let current_name = match args.get("current_name") {
            Some(value) => Some(
                value
                    .as_str()
                    .filter(|name| store::label(name, 24))
                    .ok_or("Use the existing bookmark name from multiplayer_list.")?,
            ),
            None => None,
        };
        let mut matching = self
            .preferences
            .servers
            .iter()
            .enumerate()
            .filter(|(_, server)| {
                server.address == address && current_name.is_none_or(|name| server.name == name)
            });
        let (index, _) = matching
            .next()
            .ok_or("No saved bookmark matches the supplied identity.")?;
        if matching.next().is_some() {
            return Err(if current_name.is_none() {
                "More than one bookmark has this address. Supply its current_name from multiplayer_list."
            } else {
                "Multiple bookmarks have this address and name. Choose one in Night's server list."
            });
        }
        Ok(index)
    }

    pub(crate) fn tool_launch(&self, args: &Value) -> Result<Launch, &'static str> {
        if !args.as_object().is_some_and(|a| {
            a.keys()
                .all(|key| matches!(key.as_str(), "instance" | "version" | "world"))
        }) {
            return Err(
                "Wii U play supports the selected installation and an existing local world.",
            );
        }
        if args
            .get("instance")
            .is_some_and(|v| v.as_str() != Some(&self.preferences.instance))
            || args
                .get("version")
                .is_some_and(|v| v.as_str() != Some(CLIENT_VERSION))
        {
            return Err("Select the requested installation in Night first.");
        }
        if self.online.agent_profile_refreshing() {
            return Err("Wait for the selected online profile to finish refreshing.");
        }
        let mut launch = self
            .launch_game()
            .map_err(|_| "The selected installation or world is unavailable.")?;
        // Multiplayer connections require the explicit Night bookmark tool.
        launch.server = None;
        if let Some(world) = args.get("world") {
            let id = world
                .as_str()
                .ok_or("An existing local world is required.")?;
            if !self
                .world(id)
                .is_some_and(|world| world.unavailable.is_none())
            {
                return Err("The existing world is missing, locked, or owned by another profile.");
            }
            launch.world = Some(WorldLaunch::Existing(id.to_owned()));
        }
        Ok(launch)
    }
}
