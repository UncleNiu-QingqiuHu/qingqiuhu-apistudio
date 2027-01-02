//! 测试共享夹具：RSA-2048 密钥生成是纯 CPU 的素数搜索，占 qqhu-codesign 单测耗时的大头；
//! 这里用 `OnceLock` 在每个测试进程内只生成一套 CA、叶证书与第三方叶证书，各用例复用材料，
//! 测试断言保持不变，只替换密钥来源。

use std::sync::OnceLock;

use crate::cert::{generate_ca, issue_identity, CertMaterial};
use crate::model::{CaSpec, IdentitySpec};
use crate::store::SigningIdentity;

struct Chain {
    ca: CertMaterial,
    leaf: CertMaterial,
    other: CertMaterial,
}

fn chain() -> &'static Chain {
    static CHAIN: OnceLock<Chain> = OnceLock::new();
    CHAIN.get_or_init(|| {
        let ca = generate_ca(&CaSpec {
            common_name: "测试根 CA".into(),
            organization: Some("Qingqiuhu".into()),
            organizational_unit: None,
            country: Some("CN".into()),
            state: None,
            locality: None,
            validity_days: Some(3650),
            key_bits: Some(2048),
        })
        .expect("生成测试根 CA 失败");
        let leaf = issue_identity(
            &IdentitySpec {
                ca_id: None,
                common_name: "测试签名证书".into(),
                organization: Some("Qingqiuhu".into()),
                organizational_unit: None,
                country: Some("CN".into()),
                validity_days: Some(365),
                key_bits: Some(2048),
            },
            &ca.cert_der,
            &ca.key_pkcs8_der,
        )
        .expect("签发测试叶证书失败");
        let other = issue_identity(
            &IdentitySpec {
                ca_id: None,
                common_name: "第三方签名证书".into(),
                organization: Some("Qingqiuhu".into()),
                organizational_unit: None,
                country: Some("CN".into()),
                validity_days: Some(365),
                key_bits: Some(2048),
            },
            &ca.cert_der,
            &ca.key_pkcs8_der,
        )
        .expect("签发第三方测试叶证书失败");
        Chain { ca, leaf, other }
    })
}

/// 共享的 CA 与主叶证书材料（用于证书解析、PFX 往返与签名算法用例）。
pub(crate) fn ca_and_leaf() -> (&'static CertMaterial, &'static CertMaterial) {
    let c = chain();
    (&c.ca, &c.leaf)
}

/// 共享的 (CA 证书 DER, 叶证书 DER, 叶私钥 PKCS#8 DER)（用于 PKCS#7 组装用例）。
pub(crate) fn chain_ders() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let c = chain();
    (c.ca.cert_der.clone(), c.leaf.cert_der.clone(), c.leaf.key_pkcs8_der.clone())
}

fn signing_identity(material: &CertMaterial, ca: &CertMaterial, id: &str) -> SigningIdentity {
    SigningIdentity {
        id: id.into(),
        subject: material.subject.clone(),
        fingerprint: material.fingerprint.clone(),
        cert_der: material.cert_der.clone(),
        chain_ders: vec![ca.cert_der.clone()],
        key_pkcs8_der: material.key_pkcs8_der.clone(),
    }
}

/// 共享的主签名身份（CN=测试签名证书，含 CA 链）。
pub(crate) fn identity() -> SigningIdentity {
    let c = chain();
    signing_identity(&c.leaf, &c.ca, "fixture-leaf")
}

/// 共享的第三方签名身份（CN=第三方签名证书），用于第三方签名跳过用例。
pub(crate) fn other_identity() -> SigningIdentity {
    let c = chain();
    signing_identity(&c.other, &c.ca, "fixture-other")
}
