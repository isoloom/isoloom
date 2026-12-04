//! Cloud images published packed: Kali's, a `.tar.xz` holding a raw disk, which Proxmox's
//! download API can't unpack (its `iso` content takes a disk image as it is). The pack is
//! downloaded as `vztmpl` content (the one content Proxmox takes a `.tar.xz` as), checked
//! against its publisher's SHA-256 like every pinned image, then unpacked on the node over the
//! SSH the module already signs in with (its snippets), converted to qcow2 under the
//! environment's own image name in `var.image_datastore`'s `iso` content, and booted like any
//! cloud image. The converted image goes with the environment: deleted on the node when it is
//! destroyed. `var.image_datastore` must hold `vztmpl` content (`local` does).

use crate::hcl_builder::{BinaryOperator, Block, Expression, Template, binary, call, conditional, index, list, null, object, reference, string};
use crate::module::{ident, resource};
use crate::server::{PinnedImage, slotted};

use super::base::{download_as, is_set};

/// A packed image: the pack, pinned.
#[derive(Debug, Clone, Copy)]
pub(super) struct Packed {
    /// The `.tar.xz`, at a dated release, with its publisher's SHA-256.
    pub(super) pin: PinnedImage,
}

/// The packed amd64 image of `os`, when its publisher packs it.
pub(super) fn packed(os: &str) -> Option<Packed> {
    Some(match os {
        "kali" => Packed {
            pin: PinnedImage::sha256(
                "https://kali.download/cloud-images/kali-2026.3/kali-linux-2026.3-cloud-genericcloud-amd64.tar.xz",
                "087a9c43b6082b0a6aae666debe26c9edf6e3960a90952fc94720e755d628e58",
            ),
        },
        _ => return None,
    })
}

/// Whether image resource `image` (an OS's, by [`ident`]) is a packed one's.
pub(super) fn is_packed(image: &str) -> bool {
    image == ident("kali")
}

/// What a VM's disk is made from: the unpacked image's volume.
pub(super) fn file_id(image: &str) -> Expression {
    reference(&format!("terraform_data.{image}.output.volume"))
}

/// The pack's download and its unpacking on the node, for OS `os` (resource `id`).
pub(super) fn blocks(os: &str, id: &str, p: Packed) -> [Block; 2] {
    let pack = format!("{id}_packed");
    let download = download_as(&pack, p.pin.url, &format!("-{os}.tar.xz"), "vztmpl", Some(p.pin));
    let volume = Template::text("")
        .with_expr(reference("var.image_datastore"))
        .with_text(":iso/")
        .with_expr(slotted(&format!("-{os}.img")))
        .into_expression();
    let key = || is_set("proxmox_ssh_private_key_file");
    // Destroy-time provisioners see `self` alone: the connection goes in the input with the volume.
    let input = object([
        ("volume", volume),
        ("pack", reference(&format!("proxmox_download_file.{pack}.id"))),
        ("host", node_host()),
        ("user", reference("var.proxmox_ssh_username")),
        // The key's path, not its content: the input is kept in the state.
        ("key_file", reference("var.proxmox_ssh_private_key_file")),
        ("password", conditional(key(), null(), reference("var.proxmox_password"))),
    ]);
    let s = |field: &str| reference(&format!("self.input.{field}"));
    let connection = Block::builder("connection")
        .add_attribute(("type", string("ssh")))
        .add_attribute(("host", s("host")))
        .add_attribute(("user", s("user")))
        .add_attribute((
            "private_key",
            conditional(binary(s("key_file"), BinaryOperator::NotEq, string("")), call("file", [s("key_file")]), null()),
        ))
        .add_attribute(("password", s("password")))
        .build();
    let unpack = Template::text("set -eu; src=$(pvesm path '")
        .with_expr(s("pack"))
        .with_text("'); dst=$(pvesm path '")
        .with_expr(s("volume"))
        .with_text(
            "'); tmp=$(mktemp -d \"$(dirname \"$dst\")/.isoloom-unpack.XXXXXX\"); trap 'rm -rf \"$tmp\"' EXIT; \
             tar -xJf \"$src\" -C \"$tmp\"; raw=$(find \"$tmp\" -name '*.raw' | head -n 1); \
             [ -n \"$raw\" ] || { echo \"no raw disk in $src\" >&2; exit 1; }; \
             qemu-img convert -O qcow2 \"$raw\" \"$tmp/disk.qcow2\"; mv \"$tmp/disk.qcow2\" \"$dst\"",
        )
        .into_expression();
    let remove = Template::text("rm -f \"$(pvesm path '")
        .with_expr(s("volume"))
        .with_text("')\"")
        .into_expression();
    let exec = |script: Expression, destroy: bool| {
        let mut b = Block::builder("provisioner").add_label("remote-exec");
        if destroy {
            b = b
                .add_attribute(("when", reference("destroy")))
                .add_attribute(("on_failure", reference("continue")));
        }
        b.add_attribute(("inline", list([script]))).build()
    };
    let data = resource("terraform_data", id)
        .add_attribute(("input", input))
        .add_attribute(("triggers_replace", list([reference(&format!("proxmox_download_file.{pack}.id"))])))
        .add_block(connection)
        .add_block(exec(unpack, false))
        .add_block(exec(remove, true))
        .build();
    [download, data]
}

/// The node's SSH address: the one the module is given, else the API endpoint's host.
fn node_host() -> Expression {
    conditional(
        is_set("proxmox_ssh_address"),
        reference("var.proxmox_ssh_address"),
        index(call("regex", [string("^[a-z]+://\\[?([^]/:]+)"), reference("var.proxmox_endpoint")]), 0),
    )
}
