//! Pure application-list filtering; does not read or change Android files.
use crate::{Category, Package};

/// Search package ID and available application name, retaining original indices.
/// Original indices let details refer to the correct package after filtering.
pub fn matching_indices(rows: &[Package], category: u8, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    rows.iter().enumerate().filter_map(|(index, package)| {
        let category_matches = match category {
            1 => package.category == Category::User,
            2 => package.category == Category::System,
            3 => package.category == Category::Unknown,
            _ => true,
        };
        let text_matches = query.is_empty()
            || package.name.to_lowercase().contains(&query)
            || package.label.as_ref().is_some_and(|label| label.to_lowercase().contains(&query));
        (category_matches && text_matches).then_some(index)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtering_retains_original_indices_and_supports_names() {
        let mut rows = crate::parse(br#"<packages><package name="com.alpha" codePath="/system/app/a"/><package name="com.beta" codePath="/data/app/b" publicFlags="0"/></packages>"#).unwrap();
        rows[1].label = Some("示例应用".into());
        assert_eq!(matching_indices(&rows, 1, " COM.BETA "), vec![1]);
        assert_eq!(matching_indices(&rows, 0, "示例"), vec![1]);
        assert!(matching_indices(&rows, 2, "beta").is_empty());
        assert_eq!(matching_indices(&rows, 0, ""), vec![0, 1]);
    }
}
