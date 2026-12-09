//! 範囲の被覆を、字句の境界で確かめる（設計書 04-01「Inspection report」）。

use super::*;

fn tree(path: &str) -> Scope {
    path_scope(PathKind::Tree, path)
}

fn exact(path: &str) -> Scope {
    path_scope(PathKind::Exact, path)
}

fn name(kind: HostNameKind, name: &str) -> Scope {
    Scope::Endpoint {
        host: Host::Name(HostName {
            kind,
            name: name.into(),
        }),
        ports: Ports {
            minimum: 443,
            maximum: 443,
        },
    }
}

fn ip(kind: HostIpKind, family: Family, address: &str, prefix: Option<u8>) -> Scope {
    Scope::Endpoint {
        host: Host::Ip(HostIp {
            kind,
            family,
            address: address.into(),
            prefix_length: prefix,
        }),
        ports: Ports {
            minimum: 443,
            maximum: 443,
        },
    }
}

// 関門: 文字列の前方一致や Path::starts_with で比べると、隣の木や .. を覆ったと誤る。
#[test]
fn paths_compare_whole_components_and_reject_unreadable_forms() {
    assert!(tree("/data").covers(&exact("/data")));
    assert!(tree("/data").covers(&tree("/data/reports")));
    assert!(tree("/data").covers(&exact("/data/reports/x")));
    assert!(!tree("/data/rep").covers(&tree("/data/reports")));
    assert!(!tree("/data").covers(&exact("/database")));
    assert!(tree("/").covers(&exact("/etc/hosts")));
    assert!(tree("/").covers(&tree("/")));
    assert!(!exact("/data").covers(&tree("/data")));
    assert!(exact("/data").covers(&exact("/data")));
    assert!(!exact("/data").covers(&exact("/data/x")));
    for bad in [
        "data",
        "",
        "/data/../etc",
        "/data/./x",
        "/data//x",
        "/data/",
        "/data\\x",
        "/data\0x",
    ] {
        assert_eq!(tree(bad), Scope::All, "{bad}");
        assert_eq!(exact(bad), Scope::All, "{bad}");
    }
    assert_eq!(tree("/"), Scope::PathTree { path: "/".into() });
}

// 関門: 二つの原子の和で覆えたと判定すると、処理系の単一の原子の被覆と食い違う。
#[test]
fn ports_use_one_closed_interval_and_do_not_join() -> Result<(), Box<dyn std::error::Error>> {
    let first = Ports::new(0, 4).map(|ports| Scope::Endpoint {
        host: Host::Name(HostName {
            kind: HostNameKind::Exact,
            name: "example.com".into(),
        }),
        ports,
    });
    let second = Ports::new(5, 9).map(|ports| Scope::Endpoint {
        host: Host::Name(HostName {
            kind: HostNameKind::Exact,
            name: "example.com".into(),
        }),
        ports,
    });
    let whole = Ports::new(0, 9).map(|ports| Scope::Endpoint {
        host: Host::Name(HostName {
            kind: HostNameKind::Exact,
            name: "example.com".into(),
        }),
        ports,
    });
    let first = first.ok_or("first")?;
    let second = second.ok_or("second")?;
    let whole = whole.ok_or("whole")?;
    assert!(!first.covers(&whole));
    assert!(!second.covers(&whole));
    assert!(whole.covers(&first));
    assert!(Ports::new(9, 0).is_none());
    assert!(Ports::new(0, 65_536).is_none());
    Ok(())
}

// 関門: 接尾の一致でホストを比べると aexample.com が example.com の下に入る。
#[test]
fn host_names_compare_labels_and_exclude_the_stem() {
    assert!(
        name(HostNameKind::One, "example.com").covers(&name(HostNameKind::Exact, "a.example.com"))
    );
    assert!(
        !name(HostNameKind::One, "example.com")
            .covers(&name(HostNameKind::Exact, "a.b.example.com"))
    );
    assert!(
        !name(HostNameKind::One, "example.com").covers(&name(HostNameKind::Exact, "aexample.com"))
    );
    assert!(
        !name(HostNameKind::One, "example.com").covers(&name(HostNameKind::Exact, "example.com"))
    );
    assert!(
        name(HostNameKind::Many, "example.com")
            .covers(&name(HostNameKind::Exact, "a.b.example.com"))
    );
    assert!(
        name(HostNameKind::Many, "example.com").covers(&name(HostNameKind::One, "b.example.com"))
    );
    assert!(
        name(HostNameKind::Many, "example.com").covers(&name(HostNameKind::Many, "example.com"))
    );
    assert!(
        !name(HostNameKind::Many, "example.com").covers(&name(HostNameKind::Exact, "example.com"))
    );
    assert!(name(HostNameKind::One, "example.com").covers(&name(HostNameKind::One, "example.com")));
    assert!(
        !name(HostNameKind::Exact, "Example.com").covers(&name(HostNameKind::Exact, "example.com"))
    );
}

// 関門: 文字列の前方一致で IP を比べると 10.0.0.0/8 が 100.1.1.1 を覆う。
#[test]
fn ips_compare_bits_inside_one_family_and_keep_mapped_addresses_apart() {
    assert!(
        ip(HostIpKind::Cidr, Family::V4, "10.0.0.0", Some(8)).covers(&ip(
            HostIpKind::Exact,
            Family::V4,
            "10.1.1.1",
            None
        ))
    );
    assert!(
        !ip(HostIpKind::Cidr, Family::V4, "10.0.0.0", Some(8)).covers(&ip(
            HostIpKind::Exact,
            Family::V4,
            "100.1.1.1",
            None
        ))
    );
    assert!(
        ip(HostIpKind::Cidr, Family::V4, "10.0.0.0", Some(8)).covers(&ip(
            HostIpKind::Cidr,
            Family::V4,
            "10.0.0.0",
            Some(16)
        ))
    );
    assert!(
        !ip(HostIpKind::Cidr, Family::V4, "10.0.0.0", Some(16)).covers(&ip(
            HostIpKind::Cidr,
            Family::V4,
            "10.0.0.0",
            Some(8)
        ))
    );
    assert!(
        ip(HostIpKind::Cidr, Family::V6, "2001:db8::", Some(32)).covers(&ip(
            HostIpKind::Exact,
            Family::V6,
            "2001:db8::1",
            None
        ))
    );
    assert!(
        !ip(HostIpKind::Exact, Family::V4, "192.0.2.1", None).covers(&ip(
            HostIpKind::Cidr,
            Family::V4,
            "192.0.2.0",
            Some(24)
        ))
    );
    assert!(
        !ip(HostIpKind::Exact, Family::V4, "192.0.2.1", None).covers(&ip(
            HostIpKind::Exact,
            Family::V6,
            "::ffff:192.0.2.1",
            None
        ))
    );
    assert!(ip(HostIpKind::Cidr, Family::V6, "::", Some(0)).covers(&ip(
        HostIpKind::Exact,
        Family::V6,
        "::ffff:192.0.2.1",
        None
    )));
}

// 関門: 確認の直後の再検査は、記憶した同じ原子で覆われることに頼る。
#[test]
fn every_scope_kind_covers_itself() {
    let kinds = [
        Scope::All,
        tree("/data"),
        exact("/data/x"),
        name(HostNameKind::Exact, "example.com"),
        name(HostNameKind::One, "example.com"),
        name(HostNameKind::Many, "example.com"),
        ip(HostIpKind::Exact, Family::V4, "192.0.2.1", None),
        ip(HostIpKind::Cidr, Family::V4, "192.0.2.0", Some(24)),
        ip(HostIpKind::Exact, Family::V6, "::1", None),
        ip(HostIpKind::Cidr, Family::V6, "::", Some(0)),
    ];
    for scope in &kinds {
        assert!(scope.covers(scope), "{scope:?}");
    }
}

#[test]
fn all_covers_any_atom_and_only_all_covers_all() {
    assert!(Scope::All.covers(&tree("/data")));
    assert!(!tree("/").covers(&Scope::All));
    assert!(Scope::All.covers(&Scope::All));
}

#[test]
fn name_and_ip_do_not_cover_each_other() {
    assert!(!name(HostNameKind::Exact, "192.0.2.1").covers(&ip(
        HostIpKind::Exact,
        Family::V4,
        "192.0.2.1",
        None
    )));
    assert!(
        !ip(HostIpKind::Exact, Family::V4, "192.0.2.1", None)
            .covers(&name(HostNameKind::Exact, "192.0.2.1"))
    );
}

#[test]
fn display_uses_the_processor_notation() {
    assert_eq!(display(&Scope::All), "all targets");
    assert_eq!(display(&tree("/data")), "/data/**");
    assert_eq!(display(&tree("/")), "/**");
    assert_eq!(display(&exact("/etc/hosts")), "/etc/hosts");
    assert_eq!(
        display(&name(HostNameKind::Many, "example.com")),
        "**.example.com:443"
    );
    assert_eq!(
        display(&ip(HostIpKind::Exact, Family::V6, "::1", None)),
        "[::1]:443"
    );
}

#[test]
fn endpoint_requires_both_host_and_port_coverage() {
    let host = Host::Name(HostName {
        kind: HostNameKind::Exact,
        name: "example.com".into(),
    });
    let covering = Scope::Endpoint {
        host: host.clone(),
        ports: Ports {
            minimum: 443,
            maximum: 445,
        },
    };
    let outside = Scope::Endpoint {
        host,
        ports: Ports {
            minimum: 446,
            maximum: 447,
        },
    };
    assert!(covering.covers(&Scope::Endpoint {
        host: Host::Name(HostName {
            kind: HostNameKind::Exact,
            name: "example.com".into(),
        }),
        ports: Ports {
            minimum: 444,
            maximum: 444,
        },
    }));
    assert!(!covering.covers(&outside));
}

#[test]
fn one_does_not_cover_many_but_many_covers_a_nested_many() {
    assert!(
        !name(HostNameKind::One, "example.com").covers(&name(HostNameKind::Many, "example.com"))
    );
    assert!(
        name(HostNameKind::Many, "example.com").covers(&name(HostNameKind::Many, "a.example.com"))
    );
    assert!(
        !name(HostNameKind::Many, "a.example.com").covers(&name(HostNameKind::Many, "example.com"))
    );
}

#[test]
fn host_names_with_a_wildcard_are_unreadable() {
    assert!(name_host(HostNameKind::Exact, "*.example.com").is_none());
    assert!(name_host(HostNameKind::One, "example.com").is_some());
}
