SELECT payments.id
FROM (SELECT id FROM refunds) AS payments
JOIN extra ON extra.id = payments.id
