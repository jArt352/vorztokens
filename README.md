# VorzTokens

Un panel flotante para Windows con tus límites de uso de Claude y ChatGPT.

- Cuánto llevas gastado del límite de 5 horas y del semanal, y cuándo se renuevan.
- Los tokens que has gastado hoy en este PC.
- Se arrastra, se agranda desde los bordes y se queda pegado a los de la pantalla. En pequeño, cabe en una línea.
- Se esconde con algo a pantalla completa. Tiene un icono junto al reloj para mostrarlo o esconderlo.

## Qué necesita

| Servicio | Programa, con la sesión iniciada | Qué límites enseña |
|---|---|---|
| Claude | [Claude Code](https://code.claude.com) | Los del plan, que comparten el chat y Claude Code |
| ChatGPT | La app de ChatGPT con Codex, o Codex | Los de Codex. Los mensajes del chat no: OpenAI no los publica |

## Instalar

1. Descarga **[VorzTokens.exe](https://github.com/jArt352/vorztokens/releases/latest/download/VorzTokens.exe)** y ábrelo.
2. Si Windows avisa de que no conoce el programa (no está firmado): **Más información → Ejecutar de todas formas**.
3. Elige si quieres instalarlo o solo abrirlo. No necesita permisos de administrador.

- **Que no se abra con Windows:** clic derecho → **Abrir al iniciar Windows**.
- **Desinstalar:** Configuración de Windows → **Aplicaciones instaladas**.

Para Windows 10 y 11. De momento solo está probado en Windows 11 con una pantalla.

### Desde el código

Con [Rust](https://rustup.rs) instalado:

```powershell
cargo build --release
.\target\release\vorztokens.exe --instalar
```

## Privacidad

No lee ni guarda claves o contraseñas, y no envía nada por su cuenta. Los límites se los pregunta a los programas
oficiales (`claude -p /usage` y `codex app-server`) cada 5 minutos, solo mientras el panel está a la vista, y eso no
gasta uso. Los tokens los suma de los registros que esos programas guardan en el PC; no cuenta lo que se relee de la
memoria caché.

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

MIT. Proyecto independiente: no está afiliado a Anthropic ni a OpenAI, ni respaldado por ellas.
