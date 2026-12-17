# niri-pad

Bloc-notes posé sur le bureau de [niri], écrit en Rust pur avec [iced] et [iced_layershell], sans GTK.

La note est une surface *layer-shell* sur la couche `bottom` : elle est au-dessus du
fond d'écran et sous les fenêtres. Le texte est enregistré automatiquement dans
`~/.local/share/niri-pad/<nom>.txt`.

## Dépendances

Seulement la chaîne Rust : aucune bibliothèque GTK n'est nécessaire.

Le dossier `vendor/iced_exdevtools` est une copie de la crate du même nom, avec un
correctif d'une ligne : la 0.19.1 publiée ne compile plus avec les `winit-core` récents.
`Cargo.toml` l'utilise à la place de l'originale via `[patch.crates-io]`.

## Compilation et installation

```sh
cargo install --path .        # installe ~/.cargo/bin/niri-pad
```

## Utilisation

```
niri-pad [--name notes] [--pos top-right] [--width 360] [--height 420]
         [--margin 24] [--layer bottom] [--size 15]
```

- Cliquer dans la note pour écrire.
- `Ctrl+S` : sauvegarde immédiate. Sinon la sauvegarde se fait 0,5 s après la dernière frappe.
- `Échap` : rend le clavier aux fenêtres.
- Pour avoir plusieurs notes, lancer plusieurs instances avec des `--name` différents.

## Intégration dans niri

Dans `~/.config/niri/cfg/autostart.kdl` :

```kdl
spawn-at-startup "niri-pad"
spawn-at-startup "niri-pad" "--name" "todo" "--pos" "bottom-right"
```

En option, dans `rules.kdl`, pour ajouter une ombre :

```kdl
layer-rule {
    match namespace="^niri-pad$"
    shadow { on; }
}
```

[niri]: https://github.com/YaLTeR/niri
[iced]: https://github.com/iced-rs/iced
[iced_layershell]: https://github.com/waycrate/exwlshelleventloop
