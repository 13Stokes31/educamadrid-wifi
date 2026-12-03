use eframe::egui;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const SETTINGS_CONN: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const SSID: &str = "WEDU_PROF";
const DOMINIO: &str = "@educa.madrid.org";
const MARCA_PERFIL: &str = "io.github.stokes.educamadridwifi.managed";
const VERSION_MARCA: &str = "1";

type AjustesPerfil = HashMap<String, HashMap<String, OwnedValue>>;

// Estados y motivos de NetworkManager (nm-dbus-interface.h).
const DEVICE_TYPE_WIFI: u32 = 2;
const DEVICE_STATE_DISCONNECTED: u32 = 30;
const DEVICE_STATE_FAILED: u32 = 120;
const ACTIVE_STATE_ACTIVATED: u32 = 2;
const ACTIVE_STATE_DEACTIVATED: u32 = 4;
const UPDATE2_FLAG_TO_DISK: u32 = 0x1;

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 540.0])
            .with_resizable(false)
            .with_title("Wi-Fi Educamadrid")
            .with_app_id("educamadrid-wifi"),
        ..Default::default() // sigue el tema claro/oscuro del sistema
    };

    // ¿Ya hay un WEDU_PROF usable por este usuario? (consulta rápida a NetworkManager)
    let perfil_previo = Connection::system()
        .and_then(|conn| perfiles_wedu(&conn, None))
        .is_ok_and(|perfiles| !perfiles.is_empty());

    eframe::run_native(
        "educamadrid-wifi",
        options,
        Box::new(move |_cc| Box::new(WeduApp::new(perfil_previo)) as Box<dyn eframe::App>),
    )
}

struct WeduApp {
    username: String,
    password: String,
    show_password: bool,
    status_msg: String,
    is_connecting: bool,
    last_success: Option<bool>,
    receiver: Option<Receiver<Result<String, String>>>,
    perfil_previo: bool,
    enfocar_usuario: bool,
}

impl WeduApp {
    fn new(perfil_previo: bool) -> Self {
        Self {
            username: String::new(),
            password: String::new(),
            show_password: false,
            status_msg: String::new(),
            is_connecting: false,
            last_success: None,
            receiver: None,
            perfil_previo,
            enfocar_usuario: true,
        }
    }

    fn conectar(&mut self, ctx: &egui::Context) {
        self.show_password = false;
        let user = match normalizar_usuario(&self.username) {
            Ok(u) => u,
            Err(msg) => {
                self.last_success = Some(false);
                self.status_msg = msg;
                return;
            }
        };
        self.username = user.clone();
        self.is_connecting = true;
        self.last_success = None;
        self.status_msg = String::from("Conectando con WEDU_PROF...");

        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        let pass = self.password.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let res = connect_to_wedu(&user, &pass);
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }
}

impl eframe::App for WeduApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Escuchar el hilo de conexión
        if let Some(rx) = &self.receiver
            && let Ok(result) = rx.try_recv()
        {
            self.is_connecting = false;
            self.last_success = Some(result.is_ok());
            if result.is_ok() {
                // Ya está guardada en NetworkManager: no hace falta tenerla en pantalla.
                self.password.clear();
                self.perfil_previo = true;
            }
            self.status_msg = match result {
                Ok(msg) => msg,
                Err(msg) => msg,
            };
            self.receiver = None;
        }

        // Más contraste que el de serie de egui (texto 140/80 sobre fondo oscuro/claro).
        // Se aplica en cada frame porque eframe restablece los colores si cambia el tema.
        ctx.style_mut(|s| {
            let texto = if s.visuals.dark_mode {
                egui::Color32::from_gray(225)
            } else {
                egui::Color32::from_gray(25)
            };
            s.visuals.widgets.noninteractive.fg_stroke.color = texto;
            s.visuals.widgets.inactive.fg_stroke.color = texto;
            // Letra algo mayor que la de serie (14 px).
            for (estilo, tam) in [
                (egui::TextStyle::Body, 16.0),
                (egui::TextStyle::Button, 16.0),
                (egui::TextStyle::Small, 13.0),
            ] {
                if let Some(fuente) = s.text_styles.get_mut(&estilo) {
                    fuente.size = tam;
                }
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let oscuro = ui.visuals().dark_mode;
            let tenue = if oscuro {
                egui::Color32::from_gray(175)
            } else {
                egui::Color32::from_gray(85)
            };
            let ancho = 380.0;
            // En claro, un gris algo más oscuro para que las cajas blancas destaquen.
            let fondo_tarjeta = if oscuro {
                ui.visuals().faint_bg_color
            } else {
                egui::Color32::from_gray(236)
            };

            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                ui.heading(egui::RichText::new("Wi-Fi Educamadrid").size(28.0).strong());
                ui.label(egui::RichText::new("Red del profesorado WEDU_PROF").color(tenue));
                ui.add_space(16.0);

                // Aviso de perfil ya configurado
                if self.perfil_previo && self.last_success.is_none() && !self.is_connecting {
                    egui::Frame::none()
                        .fill(fondo_tarjeta)
                        .rounding(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.set_width(ancho + 20.0); // mismo ancho total que el formulario
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.label(
                                egui::RichText::new(
                                    "Ya hay un perfil Wi-Fi para WEDU_PROF. \
                                     Vuelve a conectar aquí si necesitas actualizar tus credenciales.",
                                )
                                .size(15.0),
                            );
                            });
                        });
                    ui.add_space(12.0);
                }

                // FORMULARIO
                egui::Frame::none()
                    .fill(fondo_tarjeta)
                    .rounding(12.0)
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(ancho);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.label(egui::RichText::new("Usuario").strong());
                            ui.add_space(4.0);
                            let usuario = ui.add(
                                egui::TextEdit::singleline(&mut self.username)
                                    .hint_text("Usuario de Educamadrid (sin @educa.madrid.org)")
                                    .desired_width(f32::INFINITY)
                                    .margin(egui::vec2(8.0, 8.0)),
                            );
                            if self.enfocar_usuario {
                                usuario.request_focus();
                                self.enfocar_usuario = false;
                            }

                            ui.add_space(14.0);

                            ui.label(egui::RichText::new("Contraseña").strong());
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let boton = egui::vec2(40.0, 36.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.password)
                                        .password(!self.show_password)
                                        .hint_text("Contraseña de EducaMadrid")
                                        .desired_width(
                                            ui.available_width()
                                                - boton.x
                                                - ui.spacing().item_spacing.x,
                                        )
                                        .margin(egui::vec2(8.0, 8.0)),
                                );
                                let ojo = egui::Button::new(egui::RichText::new("👁").size(26.0))
                                    .min_size(boton)
                                    .selected(self.show_password); // resaltado = contraseña visible
                                let ayuda = if self.show_password {
                                    "Ocultar contraseña"
                                } else {
                                    "Mostrar contraseña"
                                };
                                if ui.add(ojo).on_hover_text(ayuda).clicked() {
                                    self.show_password = !self.show_password;
                                }
                            });
                        });
                    });

                ui.add_space(22.0);

                // BOTÓN DE ACCIÓN (Intro también conecta)
                let btn_text = if self.is_connecting {
                    "Conectando..."
                } else {
                    "CONECTAR"
                };
                let btn_enabled = !self.is_connecting
                    && !self.username.trim().is_empty()
                    && !self.password.is_empty();

                ui.scope(|ui| {
                    ui.style_mut().visuals.widgets.inactive.weak_bg_fill =
                        egui::Color32::from_rgb(33, 150, 243);
                    ui.style_mut().visuals.widgets.hovered.weak_bg_fill =
                        egui::Color32::from_rgb(25, 118, 210);

                    let button = egui::Button::new(
                        egui::RichText::new(btn_text)
                            .color(egui::Color32::WHITE)
                            .strong(),
                    )
                    .min_size(egui::vec2(200.0, 45.0))
                    .rounding(25.0);

                    ui.add_enabled_ui(btn_enabled, |ui| {
                        let pulsado = ui.add(button).clicked();
                        let intro = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if pulsado || (intro && btn_enabled) {
                            self.conectar(ctx);
                        }
                    });
                });

                // TARJETA DE ESTADO (solo cuando hay algo que contar)
                if !self.status_msg.is_empty() {
                    ui.add_space(22.0);
                    let card_color = match (self.last_success, oscuro) {
                        (Some(true), false) => egui::Color32::from_rgb(232, 245, 233),
                        (Some(true), true) => egui::Color32::from_rgb(30, 60, 36),
                        (Some(false), false) => egui::Color32::from_rgb(255, 235, 238),
                        (Some(false), true) => egui::Color32::from_rgb(70, 32, 36),
                        (None, _) => fondo_tarjeta,
                    };
                    egui::Frame::none()
                        .fill(card_color)
                        .rounding(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.set_width(ancho + 20.0);
                            ui.horizontal_wrapped(|ui| {
                                if self.is_connecting {
                                    ui.spinner();
                                }
                                ui.label(egui::RichText::new(&self.status_msg).size(15.0));
                            });
                        });
                }

                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("Herramienta no oficial, sin relación con EducaMadrid.")
                        .size(13.0)
                        .color(tenue),
                );
            });
        });
    }
}

// Acepta "nombre.apellido" y también "nombre.apellido@educa.madrid.org" pegado entero.
fn normalizar_usuario(entrada: &str) -> Result<String, String> {
    let u = entrada.trim();
    let u = if u.to_lowercase().ends_with(DOMINIO) {
        &u[..u.len() - DOMINIO.len()]
    } else {
        u
    };
    if u.is_empty() || u.contains('@') || u.contains(char::is_whitespace) {
        return Err(format!(
            "❌ Usuario no válido: escribe solo la parte anterior a {DOMINIO}."
        ));
    }
    Ok(u.to_string())
}

// Perfil de conexión a{sa{sv}} (secciones → clave → valor), tal como lo describe
// la guía oficial de EducaMadrid: WPA2-Enterprise, TTLS, fase 2 PAP y SIN validar
// el certificado del servidor (EducaMadrid no publica CA ni dominio; ver README).
// `login`: usuario local dueño del perfil; ningún otro usuario del equipo puede
// usarlo (connection.permissions).
fn perfil<'a>(
    usuario: &'a str,
    contrasena: &'a str,
    login: &str,
) -> HashMap<&'static str, HashMap<&'static str, Value<'a>>> {
    let mut p = HashMap::new();

    let mut s_con = HashMap::new();
    s_con.insert("id", Value::from(SSID));
    s_con.insert("type", Value::from("802-11-wireless"));
    s_con.insert("permissions", Value::from(vec![format!("user:{login}")]));
    p.insert("connection", s_con);

    p.insert(
        "user",
        HashMap::from([(
            "data",
            Value::from(HashMap::from([(MARCA_PERFIL, VERSION_MARCA)])),
        )]),
    );

    let mut s_wifi = HashMap::new();
    s_wifi.insert("ssid", Value::from(SSID.as_bytes().to_vec())); // ssid es 'ay' (bytes)
    s_wifi.insert("mode", Value::from("infrastructure"));
    s_wifi.insert("security", Value::from("802-11-wireless-security"));
    p.insert("802-11-wireless", s_wifi);

    let mut s_sec = HashMap::new();
    s_sec.insert("key-mgmt", Value::from("wpa-eap"));
    p.insert("802-11-wireless-security", s_sec);

    let mut s_eap = HashMap::new();
    s_eap.insert("eap", Value::from(vec!["ttls"]));
    s_eap.insert("phase2-auth", Value::from("pap"));
    s_eap.insert("identity", Value::from(usuario));
    s_eap.insert("password", Value::from(contrasena));
    p.insert("802-1x", s_eap);

    let mut s_ipv4 = HashMap::new();
    s_ipv4.insert("method", Value::from("auto"));
    p.insert("ipv4", s_ipv4);

    let mut s_ipv6 = HashMap::new();
    s_ipv6.insert("method", Value::from("auto"));
    p.insert("ipv6", s_ipv6);

    p
}

// Crea el perfil WEDU_PROF y lo activa hablando con NetworkManager por D-Bus (la
// contraseña no aparece en `ps`). El perfil nuevo vive solo en memoria hasta que
// conecta: si falla, se descarta y el perfil anterior (si lo había) sigue intacto.
fn connect_to_wedu(usuario: &str, contrasena: &str) -> Result<String, String> {
    let conn = Connection::system()
        .map_err(|e| format!("❌ No se pudo hablar con el sistema (D-Bus): {e}"))?;

    let dev = wifi_device(&conn)?;
    let login = std::env::var("USER").map_err(|_| {
        "❌ No se pudo determinar tu usuario local. Por seguridad, no se creará el perfil."
            .to_string()
    })?;
    if login.is_empty() || login.contains(':') {
        return Err(
            "❌ El nombre de tu usuario local no es válido para NetworkManager.".to_string(),
        );
    }

    // Solo se retiran perfiles persistentes que ya existían al empezar el intento.
    let anteriores = perfiles_wedu(&conn, Some(&login));

    let raiz = ObjectPath::try_from("/").unwrap();
    let mut opciones: HashMap<&str, Value> = HashMap::new();
    opciones.insert("persist", Value::from("memory"));

    let reply = conn
        .call_method(
            Some(NM),
            NM_PATH,
            Some(NM),
            "AddAndActivateConnection2",
            &(perfil(usuario, contrasena, &login), &dev, &raiz, opciones),
        )
        .map_err(|e| format!("❌ No se pudo crear la conexión: {e}"))?;
    let (nuevo, activa, _): (
        OwnedObjectPath,
        OwnedObjectPath,
        HashMap<String, OwnedValue>,
    ) = reply
        .body()
        .deserialize()
        .map_err(|e| format!("❌ Respuesta inesperada de NetworkManager: {e}"))?;

    if let Err(msg) = esperar_activacion(&conn, &activa, &dev) {
        // Borrar el perfil en memoria también cancela un intento que siga en curso.
        if borrar(&conn, &nuevo).is_err() {
            return Err(format!("{msg} No se pudo retirar el perfil temporal."));
        }
        return Err(msg);
    }

    // Ha conectado: ahora sí se guarda en disco y se retiran los perfiles antiguos.
    let guardado = conn.call_method(
        Some(NM),
        nuevo.as_str(),
        Some(SETTINGS_CONN),
        "Update2",
        &(
            HashMap::<&str, HashMap<&str, Value>>::new(), // vacío = mantener ajustes
            UPDATE2_FLAG_TO_DISK,
            HashMap::<&str, Value>::new(),
        ),
    );
    if let Err(e) = guardado {
        return Ok(format!(
            "⚠️ Conectado, pero no se pudo guardar el perfil (habrá que repetirlo la próxima vez): {e}"
        ));
    }
    let Ok(anteriores) = anteriores else {
        return Ok(
            "⚠️ Conectado y guardado. No se pudieron consultar los perfiles anteriores.".into(),
        );
    };
    if retirar_perfiles_anteriores(&conn, &anteriores, &nuevo, &login).is_err() {
        return Ok("⚠️ Conectado y guardado. No se pudieron retirar todos los perfiles anteriores de la aplicación.".into());
    }
    Ok("✅ ¡Conectado con éxito! El perfil queda guardado.".to_string())
}

fn retirar_perfiles_anteriores(
    conn: &Connection,
    anteriores: &[OwnedObjectPath],
    nuevo: &OwnedObjectPath,
    login: &str,
) -> Result<(), zbus::Error> {
    if anteriores.is_empty() {
        return Ok(());
    }

    let mut resultado = Ok(());
    for ruta in perfiles_wedu(conn, Some(login))? {
        if &ruta != nuevo
            && anteriores.contains(&ruta)
            && let Err(error) = borrar(conn, &ruta)
        {
            resultado = Err(error);
        }
    }
    resultado
}

// Lee una propiedad D-Bus de un objeto de NetworkManager.
fn propiedad(conn: &Connection, path: &str, iface: &str, nombre: &str) -> Option<OwnedValue> {
    conn.call_method(
        Some(NM),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(iface, nombre),
    )
    .ok()?
    .body()
    .deserialize::<OwnedValue>()
    .ok()
}

// El aviso de inicio admite cualquier perfil para el SSID. Para limpiarlos
// se pide, además, que sean perfiles guardados por la app para el usuario.
fn perfiles_wedu(
    conn: &Connection,
    solo_de_usuario: Option<&str>,
) -> Result<Vec<OwnedObjectPath>, zbus::Error> {
    let reply = conn.call_method(
        Some(NM),
        "/org/freedesktop/NetworkManager/Settings",
        Some("org.freedesktop.NetworkManager.Settings"),
        "ListConnections",
        &(),
    )?;
    let paths: Vec<OwnedObjectPath> = reply.body().deserialize()?;
    Ok(paths
        .into_iter()
        .filter_map(|ruta| {
            let ajustes: AjustesPerfil = conn
                .call_method(
                    Some(NM),
                    ruta.as_str(),
                    Some(SETTINGS_CONN),
                    "GetSettings",
                    &(),
                )
                .ok()?
                .body()
                .deserialize()
                .ok()?;
            let coincide = match solo_de_usuario {
                None => es_perfil_wedu(&ajustes),
                Some(login) => {
                    es_perfil_de_la_app(&ajustes, login)
                        && propiedad(conn, ruta.as_str(), SETTINGS_CONN, "Unsaved")
                            .and_then(|valor| bool::try_from(valor).ok())
                            == Some(false)
                }
            };
            coincide.then_some(ruta)
        })
        .collect())
}

fn es_perfil_wedu(ajustes: &AjustesPerfil) -> bool {
    let tipo = ajustes
        .get("connection")
        .and_then(|conexion| conexion.get("type"))
        .and_then(|valor| <&str>::try_from(valor).ok());
    let ssid = ajustes
        .get("802-11-wireless")
        .and_then(|wifi| wifi.get("ssid"))
        .and_then(|valor| Vec::<u8>::try_from(valor.try_clone().ok()?).ok());
    tipo == Some("802-11-wireless") && ssid.as_deref() == Some(SSID.as_bytes())
}

fn es_perfil_de_la_app(ajustes: &AjustesPerfil, login: &str) -> bool {
    if !es_perfil_wedu(ajustes) {
        return false;
    }
    let permisos = ajustes
        .get("connection")
        .and_then(|conexion| conexion.get("permissions"))
        .and_then(|valor| Vec::<String>::try_from(valor.try_clone().ok()?).ok());
    let usuario = format!("user:{login}");
    let privado = permisos.as_deref().is_some_and(|permisos| {
        matches!(permisos, [permiso] if permiso.strip_suffix(':').unwrap_or(permiso) == usuario)
    });
    let datos = ajustes
        .get("user")
        .and_then(|user| user.get("data"))
        .and_then(|valor| HashMap::<String, String>::try_from(valor.try_clone().ok()?).ok());
    privado
        && datos
            .as_ref()
            .and_then(|datos| datos.get(MARCA_PERFIL))
            .map(String::as_str)
            == Some(VERSION_MARCA)
}

fn borrar(conn: &Connection, perfil: &OwnedObjectPath) -> Result<(), zbus::Error> {
    conn.call_method(
        Some(NM),
        perfil.as_str(),
        Some(SETTINGS_CONN),
        "Delete",
        &(),
    )?;
    Ok(())
}

// Tarjeta Wi-Fi utilizable: la primera que NetworkManager gestiona y no está
// apagada (estado >= DISCONNECTED). Distingue "no hay tarjeta" de "Wi-Fi apagado".
fn wifi_device(conn: &Connection) -> Result<OwnedObjectPath, String> {
    let devices: Vec<OwnedObjectPath> = conn
        .call_method(Some(NM), NM_PATH, Some(NM), "GetDevices", &())
        .ok()
        .and_then(|r| r.body().deserialize().ok())
        .unwrap_or_default();
    let dev_iface = "org.freedesktop.NetworkManager.Device";
    let leer = |d: &OwnedObjectPath, nombre| {
        propiedad(conn, d.as_str(), dev_iface, nombre)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0)
    };

    let wifis: Vec<_> = devices
        .into_iter()
        .filter(|d| leer(d, "DeviceType") == DEVICE_TYPE_WIFI)
        .collect();
    if wifis.is_empty() {
        return Err("❌ No se encontró ninguna tarjeta Wi-Fi.".to_string());
    }
    wifis
        .into_iter()
        .find(|d| leer(d, "State") >= DEVICE_STATE_DISCONNECTED)
        .ok_or_else(|| "❌ El Wi-Fi está apagado. Actívalo y vuelve a intentarlo.".to_string())
}

// Traduce el motivo de fallo del dispositivo (NMDeviceStateReason) a algo legible.
fn explicar_motivo(motivo: u32) -> String {
    match motivo {
        5 => "❌ NetworkManager no pudo obtener una dirección IP.".to_string(),
        7 => "❌ NetworkManager no recibió las credenciales necesarias.".to_string(),
        8 => "❌ Se interrumpió la autenticación Wi-Fi.".to_string(),
        9 => "❌ No se pudo configurar la autenticación Wi-Fi.".to_string(),
        10 => "❌ Falló la autenticación Wi-Fi.".to_string(),
        11 => "❌ Se agotó el tiempo de autenticación Wi-Fi.".to_string(),
        15..=17 => "❌ El cliente DHCP falló al obtener una dirección IP.".to_string(),
        53 => format!("❌ No se encuentra la red {SSID}. ¿Estás en el centro?"),
        n => format!("❌ No se pudo conectar (motivo {n} de NetworkManager)."),
    }
}

// Sondea la conexión activa hasta ~30 s, anotando el motivo si el dispositivo falla.
fn esperar_activacion(
    conn: &Connection,
    activa: &OwnedObjectPath,
    dev: &OwnedObjectPath,
) -> Result<(), String> {
    let mut motivo = None;
    for i in 0..60 {
        thread::sleep(Duration::from_millis(500));

        if let Some((estado, m)) = propiedad(
            conn,
            dev.as_str(),
            "org.freedesktop.NetworkManager.Device",
            "StateReason",
        )
        .and_then(|v| <(u32, u32)>::try_from(v).ok())
            && estado == DEVICE_STATE_FAILED
        {
            motivo = Some(m);
        }

        let estado = propiedad(
            conn,
            activa.as_str(),
            "org.freedesktop.NetworkManager.Connection.Active",
            "State",
        )
        .and_then(|v| u32::try_from(v).ok());
        match estado {
            Some(ACTIVE_STATE_ACTIVATED) => return Ok(()),
            Some(ACTIVE_STATE_DEACTIVATED) => {}
            Some(_) => continue, // activándose
            // La conexión activa desapareció (NM la retira al fallar): también es fallo.
            None if i > 0 => {}
            None => continue,
        }
        return Err(match motivo {
            Some(m) => explicar_motivo(m),
            None => format!("❌ No se pudo conectar a {SSID}. NetworkManager no indicó la causa."),
        });
    }
    Err(format!(
        "❌ La conexión tardó demasiado. Revisa que {SSID} esté al alcance."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usuario_se_normaliza() {
        assert_eq!(normalizar_usuario("  ana.lopez ").unwrap(), "ana.lopez");
        assert_eq!(
            normalizar_usuario("ana.lopez@Educa.Madrid.org").unwrap(),
            "ana.lopez"
        );
    }

    #[test]
    fn usuario_invalido_se_rechaza() {
        for mal in ["", "   ", "ana lopez", "ana@gmail.com", "@educa.madrid.org"] {
            assert!(normalizar_usuario(mal).is_err(), "debería rechazar {mal:?}");
        }
    }

    #[test]
    fn perfil_sigue_la_guia_oficial() {
        let p = perfil("ana.lopez", "secreta", "ana");
        assert_eq!(
            p["802-11-wireless-security"]["key-mgmt"],
            Value::from("wpa-eap")
        );
        assert_eq!(p["802-1x"]["eap"], Value::from(vec!["ttls"]));
        assert_eq!(p["802-1x"]["phase2-auth"], Value::from("pap"));
        assert_eq!(p["802-1x"]["identity"], Value::from("ana.lopez"));
        assert_eq!(
            p["802-11-wireless"]["ssid"],
            Value::from(b"WEDU_PROF".to_vec())
        );
        assert_eq!(
            p["connection"]["permissions"],
            Value::from(vec!["user:ana".to_string()])
        );
    }

    fn ajustes_de_prueba() -> AjustesPerfil {
        perfil("ana.lopez", "secreta", "ana")
            .into_iter()
            .map(|(seccion, campos)| {
                let campos = campos
                    .into_iter()
                    .map(|(clave, valor)| (clave.to_string(), OwnedValue::try_from(valor).unwrap()))
                    .collect();
                (seccion.to_string(), campos)
            })
            .collect()
    }

    #[test]
    fn el_ssid_real_determina_si_el_perfil_es_wedu() {
        let mut ajustes = ajustes_de_prueba();
        ajustes.get_mut("connection").unwrap().insert(
            "id".into(),
            OwnedValue::try_from(Value::from("Perfil renombrado")).unwrap(),
        );
        assert!(es_perfil_de_la_app(&ajustes, "ana"));

        ajustes.get_mut("connection").unwrap().insert(
            "id".into(),
            OwnedValue::try_from(Value::from(SSID)).unwrap(),
        );
        ajustes.get_mut("802-11-wireless").unwrap().insert(
            "ssid".into(),
            OwnedValue::try_from(Value::from(b"otra-red".to_vec())).unwrap(),
        );
        assert!(!es_perfil_wedu(&ajustes));
        assert!(!es_perfil_de_la_app(&ajustes, "ana"));
    }

    #[test]
    fn se_conservan_los_perfiles_compartidos_ajenos_o_sin_marca() {
        let mut ajustes = ajustes_de_prueba();
        assert!(es_perfil_de_la_app(&ajustes, "ana"));
        assert!(!es_perfil_de_la_app(&ajustes, "luis"));

        for permisos in [vec![], vec!["user:ana:", "user:luis:"]] {
            ajustes.get_mut("connection").unwrap().insert(
                "permissions".into(),
                OwnedValue::try_from(Value::from(permisos)).unwrap(),
            );
            assert!(es_perfil_wedu(&ajustes));
            assert!(!es_perfil_de_la_app(&ajustes, "ana"));
        }

        ajustes.get_mut("connection").unwrap().insert(
            "permissions".into(),
            OwnedValue::try_from(Value::from(vec!["user:ana:"])).unwrap(),
        );
        assert!(es_perfil_de_la_app(&ajustes, "ana"));
        ajustes.remove("user");
        assert!(es_perfil_wedu(&ajustes));
        assert!(!es_perfil_de_la_app(&ajustes, "ana"));
    }

    #[test]
    fn los_mensajes_distinguen_credenciales_autenticacion_y_dhcp() {
        assert!(explicar_motivo(7).contains("no recibió las credenciales"));
        for motivo in [8, 9, 10, 11] {
            assert!(explicar_motivo(motivo).contains("autenticación Wi-Fi"));
        }
        assert!(explicar_motivo(17).contains("DHCP"));
        assert!(explicar_motivo(53).contains(SSID));
    }
}
