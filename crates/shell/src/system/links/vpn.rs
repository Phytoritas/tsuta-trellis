mod ras;
use super::Problem;
use windows::Networking::Vpn::*;
use windows::core::Interface;

#[derive(Clone, PartialEq, Eq, Default)]
pub struct VpnId {
    pub name: String,
    pub book: String,
    pub all_users: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VpnState {
    Connected,
    Changing,
    Disconnected,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Vpn {
    pub id: VpnId,
    pub state: VpnState,
}

struct Route {
    vpn: Vpn,
    agent: Option<(VpnManagementAgent, IVpnProfile)>,
    ras: Option<ras::Entry>,
}

fn status(profile: &IVpnProfile) -> VpnState {
    let current = profile
        .cast::<VpnNativeProfile>()
        .and_then(|p| p.ConnectionStatus())
        .or_else(|_| {
            profile
                .cast::<VpnPlugInProfile>()
                .and_then(|p| p.ConnectionStatus())
        });
    match current {
        Ok(VpnManagementConnectionStatus::Connected) => VpnState::Connected,
        Ok(
            VpnManagementConnectionStatus::Connecting
            | VpnManagementConnectionStatus::Disconnecting,
        ) => VpnState::Changing,
        _ => VpnState::Disconnected,
    }
}

fn routes() -> Vec<Route> {
    let mut routes: Vec<_> = ras::entries()
        .into_iter()
        .map(|entry| {
            let state = entry
                .live
                .map_or(VpnState::Disconnected, |(_, state)| state);
            let vpn = Vpn {
                id: entry.id.clone(),
                state,
            };
            Route {
                vpn,
                agent: None,
                ras: Some(entry),
            }
        })
        .collect();
    if let Ok(agent) = VpnManagementAgent::new()
        && let Ok(profiles) = agent.GetProfilesAsync().and_then(|request| request.join())
    {
        for profile in profiles {
            let Ok(name) = profile.ProfileName() else {
                continue;
            };
            let name = name.to_string_lossy();
            let state = status(&profile);
            let mut same = routes
                .iter_mut()
                .filter(|r| r.vpn.id.name.eq_ignore_ascii_case(&name));
            if let Some(route) = same.next() {
                // A name alone cannot tell two phone books apart. Keep their explicit RAS routes.
                if same.next().is_none() {
                    route.agent = Some((agent.clone(), profile));
                    if route.vpn.state == VpnState::Disconnected {
                        route.vpn.state = state;
                    }
                }
            } else {
                let vpn = Vpn {
                    id: VpnId {
                        name,
                        ..Default::default()
                    },
                    state,
                };
                routes.push(Route {
                    vpn,
                    agent: Some((agent.clone(), profile)),
                    ras: None,
                });
            }
        }
    }
    routes.sort_by(|a, b| a.vpn.id.name.cmp(&b.vpn.id.name));
    routes
}

pub(super) fn list() -> Vec<Vpn> {
    routes().into_iter().map(|r| r.vpn).collect()
}

pub(super) fn change(id: &VpnId, on: bool) -> Result<(), Problem> {
    let route = routes()
        .into_iter()
        .find(|r| &r.vpn.id == id)
        .ok_or(Problem::Vpn)?;
    if route.vpn.state == VpnState::Changing || (route.vpn.state == VpnState::Connected) == on {
        return Ok(());
    }
    if let Some((agent, profile)) = route.agent {
        if on
            && profile
                .cast::<VpnNativeProfile>()
                .and_then(|p| p.UserAuthenticationMethod())
                .ok()
                == Some(VpnAuthenticationMethod::Mschapv2)
            && route.ras.as_ref().is_some_and(ras::Entry::missing_password)
        {
            return Err(Problem::VpnSignIn);
        }
        let operation = if on {
            agent.ConnectProfileAsync(&profile)
        } else {
            agent.DisconnectProfileAsync(&profile)
        };
        use VpnManagementErrorStatus as Status;
        match operation.and_then(|a| a.join()) {
            Ok(Status::Ok | Status::AlreadyConnected | Status::AlreadyDisconnecting) => {
                return Ok(());
            }
            Ok(
                Status::UserNamePassword
                | Status::GeneralAuthenticationFailure
                | Status::EapFailure,
            ) => return Err(Problem::VpnSignIn),
            Ok(Status::AccessDenied | Status::CannotFindProfile) | Err(_) => {}
            _ => return Err(Problem::Vpn),
        }
    }
    route.ras.ok_or(Problem::VpnSignIn)?.change(on)
}
