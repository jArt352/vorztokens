# VorzTokens

Un panel flotante para Windows con tus límites de uso de Claude, ChatGPT, Gemini y OpenCode. Tú eliges cuáles se ven y en qué orden.

- Cuánto llevas gastado (o cuánto te queda) de cada límite, y cuándo se renueva.
- Los tokens que has gastado hoy en este PC.
- Se arrastra, se agranda desde los bordes y se queda pegado a los de la pantalla. En pequeño, cabe en una línea.
- **Ajustes** para elegir las IA, ordenarlas arrastrando y decidir qué datos se enseñan: clic derecho → **Ajustes…**
- Se esconde con algo a pantalla completa. Tiene un icono junto al reloj para mostrarlo o esconderlo.
- Toma el color de tu fondo de pantalla, el mismo que la [Barra](https://github.com/jArt352/barra-personalizador) y [VorzLetras](https://github.com/jArt352/vorzletras). Se apaga en **Ajustes**.
- Ligero: unos 6 MB de memoria a la vista y unos 3 escondido.
- Se actualiza solo cuando sale una versión nueva y te cuenta lo que trae. Se puede apagar en **Ajustes**.

<table>
<tr>
<td align="center"><img src="docs/img/panel.png" alt="Panel con los límites de Claude, ChatGPT y Gemini, y los tokens de OpenCode" width="340"></td>
<td align="center"><img src="docs/img/ajustes.png" alt="Ventana de ajustes: qué IA se muestran, qué datos y cómo se porta el panel" width="400"></td>
</tr>
<tr>
<td align="center">El panel</td>
<td align="center">Los ajustes</td>
</tr>
</table>

En pequeño:

<img src="docs/img/compacto.png" alt="Panel en formato compacto, con las cuatro IA en una fila" width="760">

Las capturas llevan datos inventados.

## Qué necesita

| Servicio | Programa, con la sesión iniciada | Qué límites enseña |
|---|---|---|
| Claude | [Claude Code](https://code.claude.com) | Los del plan, que comparten el chat y Claude Code |
| ChatGPT | La app de ChatGPT con Codex, o Codex | Los de Codex. Los mensajes del chat no: OpenAI no los publica |
| Gemini | [Antigravity CLI](https://antigravity.google) (`agy`), 1.1.11 o posterior | Los del plan de Google en Antigravity. Los del chat de Gemini no |
| OpenCode | [OpenCode](https://opencode.ai) | No tiene límite propio: enseña los tokens y el gasto de hoy |

Con una basta. La primera vez salen las que encuentre en el PC; OpenCode se añade desde los ajustes.

## Instalar

1. Descarga **[VorzTokens.exe](https://github.com/jArt352/vorztokens/releases/latest/download/VorzTokens.exe)** y ábrelo.
2. Si Windows avisa de que no conoce el programa (no está firmado): **Más información → Ejecutar de todas formas**.
3. Elige si quieres instalarlo o solo abrirlo. No necesita permisos de administrador.

- **Que no se abra con Windows:** clic derecho → **Abrir al iniciar Windows**.
- **Actualizar:** se hace solo. Mira si hay versión nueva al abrirse y cada 6 horas, y la instala cuando no lo estás
  usando. Para apagarlo: **Ajustes → Actualizar el programa solo**. De la 0.2.1 o anterior hay que pasar a mano una vez.
- **Desinstalar:** Configuración de Windows → **Aplicaciones instaladas**.

Para Windows 10 y 11. De momento solo está probado en Windows 11 con una pantalla.

### Desde el código

Con [Rust](https://rustup.rs) instalado:

```powershell
cargo build --release
.\target\release\vorztokens.exe --instalar
```

## Privacidad

No lee ni guarda claves o contraseñas, y no envía tus datos a ningún sitio. Los límites se los pregunta a los programas
oficiales (`claude -p /usage`, `codex app-server`, `agy -p /usage` y `opencode stats`) cada 5 minutos, o cada 15 los de
Gemini y OpenCode. Solo pregunta por las IA que estén a la vista, y eso no gasta uso. Los tokens los suma de los registros que esos programas guardan en el PC; no cuenta lo que se relee de la
memoria caché.

Para actualizarse consulta la página de este repositorio en GitHub y descarga de ahí el programa. Antes de instalarlo
comprueba que el archivo coincide con la huella SHA-256 que publica GitHub. Si apagas la opción, no se conecta.

## Manejarlo desde otro programa

| Qué | Cómo |
|---|---|
| Saber si está instalado y activado | `%LOCALAPPDATA%\VorzTokens\ajustes.json`: `exe` y `activo` |
| Abrirlo o sacarlo | ejecutar `exe` sin argumentos |
| Abrirlo solo si está activado | `--inicio` |
| Desactivarlo / cerrarlo | `--desactivar` / `--cerrar` |
| Mostrarlo o esconderlo | señalar el evento `Local\VorzTokensAlternar` |

La [Barra Personalizador](https://github.com/jArt352/barra-personalizador) lo usa para su botón de uso.

`--demo` lo abre con datos inventados.

## Licencia

MIT. La carpeta `ligero` incluye código derivado de [eframe](https://github.com/emilk/egui), de Emil Ernerfeldt (MIT o Apache-2.0).

Proyecto independiente: no está afiliado a Anthropic ni a OpenAI, Google u OpenCode, ni respaldado por ellas.

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/vorz-oscuro.svg">
  <img src="docs/img/vorz-claro.svg" alt="Vorz" width="150">
</picture>

VorzTokens es un programa de **Vorz**.
